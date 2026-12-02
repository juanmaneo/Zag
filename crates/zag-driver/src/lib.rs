//! Out-of-tree driver for Zag experiments.
//!
//! The C-passthrough prototype accepts `.c` and `.rs` inputs, compiles them
//! with Clang and rustc respectively, and links the resulting objects with
//! Clang. Rustc-internal APIs can be added behind this driver as experiments
//! need HIR, MIR, or `TyCtxt` access.
#![feature(rustc_private)]

use std::path::{Path, PathBuf};
use std::process::Command;

/// Banner printed by the driver binary.
pub fn banner() -> String {
    "zag-driver: C passthrough prototype".into()
}

/// Executables used by the driver. Tests inject stub executables here, while
/// normal use discovers `clang` and `rustc` through `PATH`.
pub struct Toolchain {
    pub clang: PathBuf,
    pub rustc: PathBuf,
}

impl Default for Toolchain {
    fn default() -> Self {
        Self {
            clang: PathBuf::from("clang"),
            rustc: PathBuf::from("rustc"),
        }
    }
}

/// Files produced by one driver invocation.
#[derive(Debug, PartialEq, Eq)]
pub struct DriveResult {
    pub compiled_objects: Vec<PathBuf>,
    pub executable: PathBuf,
}

/// Compile and link `.c` and `.rs` inputs using the default toolchain.
pub fn drive(inputs: &[PathBuf]) -> Result<DriveResult, String> {
    drive_with_toolchain(inputs, &Toolchain::default())
}

/// Compile and link `.c` and `.rs` inputs using an explicit toolchain.
///
/// Rust inputs are compiled as object-producing libraries, so a mixed program
/// should provide its entry point in C and expose Rust functions with the C
/// ABI. This is an initial `zig cc`-style passthrough, not Cargo integration.
pub fn drive_with_toolchain(inputs: &[PathBuf], tools: &Toolchain) -> Result<DriveResult, String> {
    if inputs.is_empty() {
        return Err("at least one input file is required".into());
    }

    let mut objects = Vec::with_capacity(inputs.len());
    for input in inputs {
        let object = match input.extension().and_then(|ext| ext.to_str()) {
            Some("c") => compile_c(input, tools)?,
            Some("rs") => compile_rs(input, tools)?,
            ext => return Err(format!("unsupported input extension: {ext:?}")),
        };
        objects.push(object);
    }

    let executable = inputs[0].with_extension("");
    link(&objects, &executable, tools)?;
    Ok(DriveResult {
        compiled_objects: objects,
        executable,
    })
}

fn object_path(input: &Path) -> PathBuf {
    input.with_extension("zag.o")
}

fn compile_c(input: &Path, tools: &Toolchain) -> Result<PathBuf, String> {
    let object = object_path(input);
    let status = Command::new(&tools.clang)
        .arg("-c")
        .arg(input)
        .arg("-o")
        .arg(&object)
        .status()
        .map_err(|err| format!("failed to run clang: {err}"))?;
    if status.success() {
        Ok(object)
    } else {
        Err(format!("clang failed to compile {}", input.display()))
    }
}

fn compile_rs(input: &Path, tools: &Toolchain) -> Result<PathBuf, String> {
    let object = object_path(input);
    let status = Command::new(&tools.rustc)
        .arg("--crate-type=lib")
        .arg("--emit=obj")
        .arg(input)
        .arg("-o")
        .arg(&object)
        .status()
        .map_err(|err| format!("failed to run rustc: {err}"))?;
    if status.success() {
        Ok(object)
    } else {
        Err(format!("rustc failed to compile {}", input.display()))
    }
}

fn link(objects: &[PathBuf], executable: &Path, tools: &Toolchain) -> Result<(), String> {
    let status = Command::new(&tools.clang)
        .args(objects)
        .arg("-o")
        .arg(executable)
        .status()
        .map_err(|err| format!("failed to run clang linker: {err}"))?;
    if status.success() {
        Ok(())
    } else {
        Err("clang linker failed".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static NEXT_ID: AtomicUsize = AtomicUsize::new(0);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "zag-driver-{label}-{}-{}",
                std::process::id(),
                NEXT_ID.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }

        fn tools(&self, clang: &Path, rustc: &Path) -> Toolchain {
            Toolchain {
                clang: clang.to_path_buf(),
                rustc: rustc.to_path_buf(),
            }
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn shell_quote(path: &Path) -> String {
        format!("'{}'", path.display().to_string().replace('\'', "'\\''"))
    }

    fn write_clang(path: &Path, log: &Path, compile_exit: i32, link_exit: i32) {
        let script = format!(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> {}\ncase \" $* \" in *' -c '*) exit {compile_exit} ;; *) exit {link_exit} ;; esac\n",
            shell_quote(log)
        );
        write_executable(path, &script);
    }

    fn write_rustc(path: &Path, log: &Path, exit_code: i32) {
        let script = format!(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> {}\nexit {exit_code}\n",
            shell_quote(log)
        );
        write_executable(path, &script);
    }

    fn write_executable(path: &Path, contents: &str) {
        fs::write(path, contents).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn setup(
        label: &str,
        compile_exit: i32,
        link_exit: i32,
        rust_exit: i32,
    ) -> (TempDir, Toolchain, PathBuf) {
        let tmp = TempDir::new(label);
        let log = tmp.path().join("calls.log");
        let clang = tmp.path().join("clang");
        let rustc = tmp.path().join("rustc");
        fs::write(&log, "").unwrap();
        write_clang(&clang, &log, compile_exit, link_exit);
        write_rustc(&rustc, &log, rust_exit);
        let tools = tmp.tools(&clang, &rustc);
        (tmp, tools, log)
    }

    #[test]
    fn banner_mentions_driver() {
        assert!(banner().contains("zag-driver"));
    }

    #[test]
    fn drive_uses_the_default_toolchain_for_a_c_program() {
        let tmp = TempDir::new("default-toolchain");
        let input = tmp.path().join("hello.c");
        fs::write(&input, "int main(void) { return 0; }\n").unwrap();

        let result = drive(&[input]).unwrap();
        assert!(Command::new(result.executable).status().unwrap().success());
    }

    #[test]
    fn drive_compiles_c_file_with_clang_and_links() {
        let (tmp, tools, log) = setup("c", 0, 0, 0);
        let input = tmp.path().join("hello.c");
        fs::write(&input, "int main(void) { return 0; }\n").unwrap();

        let result = drive_with_toolchain(std::slice::from_ref(&input), &tools).unwrap();
        assert_eq!(result.compiled_objects, vec![input.with_extension("zag.o")]);
        assert_eq!(result.executable, input.with_extension(""));
        let calls = fs::read_to_string(log).unwrap();
        assert!(calls.contains("-c"));
        assert!(calls.contains("hello.zag.o"));
        assert!(calls.contains("-o"));
    }

    #[test]
    fn drive_compiles_rust_file_with_rustc_and_links() {
        let (tmp, tools, log) = setup("rust", 0, 0, 0);
        let input = tmp.path().join("hello.rs");
        fs::write(&input, "pub extern \"C\" fn answer() -> i32 { 42 }\n").unwrap();

        let result = drive_with_toolchain(std::slice::from_ref(&input), &tools).unwrap();
        assert_eq!(result.compiled_objects, vec![input.with_extension("zag.o")]);
        let calls = fs::read_to_string(log).unwrap();
        assert!(calls.contains("--crate-type=lib --emit=obj"));
        assert!(calls.contains("hello.rs"));
    }

    #[test]
    fn drive_compiles_mixed_inputs_then_links_all_objects() {
        let (tmp, tools, log) = setup("mixed", 0, 0, 0);
        let c_input = tmp.path().join("main.c");
        let rs_input = tmp.path().join("module.rs");
        fs::write(&c_input, "int main(void) { return answer(); }\n").unwrap();
        fs::write(&rs_input, "pub extern \"C\" fn answer() -> i32 { 42 }\n").unwrap();

        let result = drive_with_toolchain(&[c_input, rs_input], &tools).unwrap();
        assert_eq!(result.compiled_objects.len(), 2);
        let calls = fs::read_to_string(log).unwrap();
        assert_eq!(calls.lines().count(), 3);
        let link_call = calls.lines().nth(2).unwrap();
        assert!(link_call.contains("main.zag.o"));
        assert!(link_call.contains("module.zag.o"));
    }

    #[test]
    fn drive_rejects_empty_input_list() {
        let (tmp, tools, _) = setup("empty", 0, 0, 0);
        assert_eq!(
            drive_with_toolchain(&[], &tools).unwrap_err(),
            "at least one input file is required"
        );
        drop(tmp);
    }

    #[test]
    fn drive_rejects_unsupported_extension_before_running_tools() {
        let (tmp, tools, log) = setup("unsupported", 0, 0, 0);
        let input = tmp.path().join("hello.txt");
        fs::write(&input, "not code\n").unwrap();
        let err = drive_with_toolchain(std::slice::from_ref(&input), &tools).unwrap_err();
        assert!(err.contains("unsupported input extension"));
        assert!(fs::read_to_string(log).unwrap().is_empty());
    }

    #[test]
    fn drive_reports_c_compile_failure() {
        let (tmp, tools, _) = setup("clang-fail", 1, 0, 0);
        let input = tmp.path().join("bad.c");
        fs::write(&input, "bad C\n").unwrap();
        assert!(
            drive_with_toolchain(&[input], &tools)
                .unwrap_err()
                .contains("clang failed to compile")
        );
    }

    #[test]
    fn drive_reports_rust_compile_failure() {
        let (tmp, tools, _) = setup("rustc-fail", 0, 0, 1);
        let input = tmp.path().join("bad.rs");
        fs::write(&input, "bad Rust\n").unwrap();
        assert!(
            drive_with_toolchain(&[input], &tools)
                .unwrap_err()
                .contains("rustc failed to compile")
        );
    }

    #[test]
    fn drive_reports_link_failure() {
        let (tmp, tools, _) = setup("link-fail", 0, 1, 0);
        let input = tmp.path().join("main.c");
        fs::write(&input, "int main(void) { return 0; }\n").unwrap();
        assert_eq!(
            drive_with_toolchain(&[input], &tools).unwrap_err(),
            "clang linker failed"
        );
    }

    #[test]
    fn drive_reports_missing_tool_executables() {
        let (tmp, _, _) = setup("missing-tools", 0, 0, 0);
        let tools = tmp.tools(
            &tmp.path().join("missing-clang"),
            &tmp.path().join("missing-rustc"),
        );
        let c_input = tmp.path().join("missing.c");
        fs::write(&c_input, "int main(void) { return 0; }\n").unwrap();
        assert!(
            drive_with_toolchain(&[c_input], &tools)
                .unwrap_err()
                .contains("failed to run clang:")
        );

        let rs_input = tmp.path().join("missing.rs");
        fs::write(&rs_input, "pub fn f() {}\n").unwrap();
        assert!(
            drive_with_toolchain(&[rs_input], &tools)
                .unwrap_err()
                .contains("failed to run rustc:")
        );
    }

    #[test]
    fn drive_reports_missing_linker_executable() {
        let tmp = TempDir::new("missing-linker");
        let tools = tmp.tools(&tmp.path().join("missing-clang"), &tmp.path().join("rustc"));
        let err = link(&[], &tmp.path().join("output"), &tools).unwrap_err();
        assert!(err.contains("failed to run clang linker:"));
    }
}
