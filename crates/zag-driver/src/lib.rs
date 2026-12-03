//! Out-of-tree driver for Zag experiments.
//!
//! The C-passthrough prototype accepts `.c` and `.rs` inputs, compiles them
//! with Clang and rustc respectively, and links the resulting objects with
//! Clang. Rustc-internal APIs can be added behind this driver as experiments
//! need HIR, MIR, or `TyCtxt` access.
#![feature(rustc_private)]

use std::ffi::OsString;
use std::fmt;
use std::fs;
use std::io;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};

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
    /// Temporary object paths; they are removed before `drive*` returns.
    pub compiled_objects: Vec<PathBuf>,
    pub executable: PathBuf,
}

/// Driver options parsed from the command line.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Options {
    /// Executable path (`-o`); defaults to the first input without extension.
    pub output: Option<PathBuf>,
    /// Target triple (`--target=`), forwarded to clang and rustc.
    pub target: Option<String>,
}

/// Errors from argument parsing and driving.
#[derive(Debug)]
pub enum DriveError {
    MissingOutputValue,
    EmptyTarget,
    UnknownOption(String),
    NoInputs,
    UnsupportedExtension(PathBuf),
    OutputExists(PathBuf),
    Inspect {
        path: PathBuf,
        source: io::Error,
    },
    Staging {
        path: PathBuf,
        source: io::Error,
    },
    Spawn {
        tool: &'static str,
        source: io::Error,
    },
    ToolFailed {
        tool: &'static str,
        input: Option<PathBuf>,
        status: ExitStatus,
    },
    Publish {
        path: PathBuf,
        source: io::Error,
    },
    Cleanup {
        path: PathBuf,
        source: io::Error,
    },
}

impl fmt::Display for DriveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingOutputValue => write!(f, "-o requires a value"),
            Self::EmptyTarget => write!(f, "--target= requires a value"),
            Self::UnknownOption(option) => write!(f, "unknown option: {option}"),
            Self::NoInputs => write!(f, "at least one input file is required"),
            Self::UnsupportedExtension(path) => {
                write!(f, "unsupported input extension: {}", path.display())
            }
            Self::OutputExists(path) => write!(f, "output already exists: {}", path.display()),
            Self::Inspect { path, source } => {
                write!(f, "cannot inspect {}: {source}", path.display())
            }
            Self::Staging { path, source } => {
                write!(
                    f,
                    "cannot create staging directory {}: {source}",
                    path.display()
                )
            }
            Self::Spawn { tool, source } => write!(f, "failed to run {tool}: {source}"),
            Self::ToolFailed {
                tool,
                input: Some(input),
                status,
            } => write!(f, "{tool} failed to compile {}: {status}", input.display()),
            Self::ToolFailed { tool, status, .. } => write!(f, "{tool} failed: {status}"),
            Self::Publish { path, source } => {
                write!(f, "cannot publish {}: {source}", path.display())
            }
            Self::Cleanup { path, source } => {
                write!(f, "cannot remove {}: {source}", path.display())
            }
        }
    }
}

impl std::error::Error for DriveError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Inspect { source, .. }
            | Self::Staging { source, .. }
            | Self::Spawn { source, .. }
            | Self::Publish { source, .. }
            | Self::Cleanup { source, .. } => Some(source),
            _ => None,
        }
    }
}

/// Split command-line arguments into inputs and [`Options`].
pub fn parse_args(args: Vec<OsString>) -> Result<(Vec<PathBuf>, Options), DriveError> {
    let mut inputs = Vec::new();
    let mut options = Options::default();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        if arg == "-o" {
            options.output = Some(PathBuf::from(
                args.next().ok_or(DriveError::MissingOutputValue)?,
            ));
        } else if let Some(target) = arg.to_str().and_then(|s| s.strip_prefix("--target=")) {
            if target.is_empty() {
                return Err(DriveError::EmptyTarget);
            }
            options.target = Some(target.to_string());
        } else if arg.to_string_lossy().starts_with('-') {
            return Err(DriveError::UnknownOption(arg.to_string_lossy().into()));
        } else {
            inputs.push(PathBuf::from(arg));
        }
    }
    Ok((inputs, options))
}

/// Compile and link `.c` and `.rs` inputs using the default toolchain.
pub fn drive(inputs: &[PathBuf], options: &Options) -> Result<DriveResult, DriveError> {
    drive_with_options(inputs, options, &Toolchain::default())
}

/// Compile and link `.c` and `.rs` inputs using an explicit toolchain.
///
/// Rust inputs are compiled as object-producing libraries, so a mixed program
/// should provide its entry point in C and expose Rust functions with the C
/// ABI. This is an initial `zig cc`-style passthrough, not Cargo integration.
pub fn drive_with_toolchain(
    inputs: &[PathBuf],
    tools: &Toolchain,
) -> Result<DriveResult, DriveError> {
    drive_with_options(inputs, &Options::default(), tools)
}

#[derive(Clone, Copy)]
enum Kind {
    C,
    Rust,
}

/// Like [`drive_with_toolchain`], with explicit [`Options`].
///
/// All input extensions are validated before any tool runs. Objects and the
/// linked executable are produced in a private staging directory next to the
/// output. The executable is published with a hard link, which atomically
/// fails rather than overwrite an existing path. A leftover staging directory
/// with the same name is an error rather than something to reuse.
///
/// If staging cleanup fails after publication, [`DriveError::Cleanup`] is
/// returned and the complete executable remains at the destination.
pub fn drive_with_options(
    inputs: &[PathBuf],
    options: &Options,
    tools: &Toolchain,
) -> Result<DriveResult, DriveError> {
    if inputs.is_empty() {
        return Err(DriveError::NoInputs);
    }
    let kinds = inputs
        .iter()
        .map(
            |input| match input.extension().and_then(|ext| ext.to_str()) {
                Some("c") => Ok(Kind::C),
                Some("rs") => Ok(Kind::Rust),
                _ => Err(DriveError::UnsupportedExtension(input.clone())),
            },
        )
        .collect::<Result<Vec<_>, _>>()?;

    let executable = options
        .output
        .clone()
        .unwrap_or_else(|| inputs[0].with_extension(""));
    ensure_absent(&executable)?;
    let mut staging = Staging::create(&executable)?;

    let mut objects = Vec::with_capacity(inputs.len());
    for (index, (input, kind)) in inputs.iter().zip(kinds).enumerate() {
        let object = staging.path.join(format!("zag-{index}.o"));
        match kind {
            Kind::C => compile_c(input, &object, options, tools)?,
            Kind::Rust => compile_rs(input, &object, options, tools)?,
        }
        objects.push(object);
    }
    let staged = staging.path.join("a.out");
    link(&objects, &staged, options, tools)?;
    fs::hard_link(&staged, &executable).map_err(|source| DriveError::Publish {
        path: executable.clone(),
        source,
    })?;
    staging.finish()?;
    Ok(DriveResult {
        compiled_objects: objects,
        executable,
    })
}

/// Private (0700) directory next to the output, removed on drop.
struct Staging {
    path: PathBuf,
    armed: bool,
}

impl Staging {
    /// Named `.zag-stage-<pid>-<output name>`: unique per process and output,
    /// and a leftover with that name fails instead of being reused.
    fn create(output: &Path) -> Result<Self, DriveError> {
        let mut name = OsString::from(format!(".zag-stage-{}-", std::process::id()));
        name.push(output.file_name().unwrap_or_default());
        let path = output.parent().unwrap_or(Path::new("")).join(name);
        fs::DirBuilder::new()
            .mode(0o700)
            .create(&path)
            .map_err(|source| DriveError::Staging {
                path: path.clone(),
                source,
            })?;
        Ok(Self { path, armed: true })
    }

    fn finish(&mut self) -> Result<(), DriveError> {
        fs::remove_dir_all(&self.path).map_err(|source| DriveError::Cleanup {
            path: self.path.clone(),
            source,
        })?;
        self.armed = false;
        Ok(())
    }
}

impl Drop for Staging {
    fn drop(&mut self) {
        // Best effort; the primary error is what the caller needs.
        if self.armed {
            let _ = fs::remove_dir_all(&self.path);
        }
    }
}

fn ensure_absent(path: &Path) -> Result<(), DriveError> {
    match fs::symlink_metadata(path) {
        Ok(_) => Err(DriveError::OutputExists(path.to_path_buf())),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(source) => Err(DriveError::Inspect {
            path: path.to_path_buf(),
            source,
        }),
    }
}

fn run(mut command: Command, tool: &'static str, input: Option<&Path>) -> Result<(), DriveError> {
    let status = command
        .status()
        .map_err(|source| DriveError::Spawn { tool, source })?;
    if status.success() {
        Ok(())
    } else {
        Err(DriveError::ToolFailed {
            tool,
            input: input.map(Path::to_path_buf),
            status,
        })
    }
}

fn clang_target(command: &mut Command, options: &Options) {
    if let Some(target) = &options.target {
        command.arg(format!("--target={target}"));
    }
}

fn compile_c(
    input: &Path,
    object: &Path,
    options: &Options,
    tools: &Toolchain,
) -> Result<(), DriveError> {
    let mut command = Command::new(&tools.clang);
    clang_target(&mut command, options);
    command.arg("-c").arg(input).arg("-o").arg(object);
    run(command, "clang", Some(input))
}

fn compile_rs(
    input: &Path,
    object: &Path,
    options: &Options,
    tools: &Toolchain,
) -> Result<(), DriveError> {
    let mut command = Command::new(&tools.rustc);
    if let Some(target) = &options.target {
        command.arg("--target").arg(target);
    }
    command
        .arg("--crate-type=lib")
        .arg("--emit=obj")
        .arg(input)
        .arg("-o")
        .arg(object);
    run(command, "rustc", Some(input))
}

fn link(
    objects: &[PathBuf],
    executable: &Path,
    options: &Options,
    tools: &Toolchain,
) -> Result<(), DriveError> {
    let mut command = Command::new(&tools.clang);
    clang_target(&mut command, options);
    command.args(objects).arg("-o").arg(executable);
    run(command, "clang linker", None)
}

#[cfg(test)]
mod tests {
    // The coverage gate measures each test binary separately, so these unit
    // tests must reach every branch that tests/safety.rs reaches, and vice versa.
    use super::*;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Mutex, MutexGuard, PoisonError};

    static NEXT_ID: AtomicUsize = AtomicUsize::new(0);
    // Stubs are written and then exec'd. A fork in a concurrently running test
    // can inherit a still-open write fd, making exec fail with ETXTBSY, so every
    // test that owns a TempDir runs while holding this lock.
    static SERIAL: Mutex<()> = Mutex::new(());

    struct TempDir {
        path: PathBuf,
        _serial: MutexGuard<'static, ()>,
    }

    impl TempDir {
        fn new(label: &str) -> Self {
            let guard = SERIAL.lock().unwrap_or_else(PoisonError::into_inner);
            let path = std::env::temp_dir().join(format!(
                "zag-driver-{label}-{}-{}",
                std::process::id(),
                NEXT_ID.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&path).unwrap();
            Self {
                path,
                _serial: guard,
            }
        }

        fn path(&self) -> &Path {
            &self.path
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
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn shell_quote(path: &Path) -> String {
        format!("'{}'", path.display().to_string().replace('\'', "'\\''"))
    }

    fn write_clang(path: &Path, log: &Path, compile_exit: i32, link_exit: i32) {
        let script = format!(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> {}\nfor out do :; done\nprintf stub > \"$out\" || exit 99\ncase \" $* \" in *' -c '*) exit {compile_exit} ;; *) exit {link_exit} ;; esac\n",
            shell_quote(log)
        );
        write_executable(path, &script);
    }

    fn write_rustc(path: &Path, log: &Path, exit_code: i32) {
        let script = format!(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> {}\nfor out do :; done\nprintf stub > \"$out\" || exit 99\nexit {exit_code}\n",
            shell_quote(log)
        );
        write_executable(path, &script);
    }

    fn write_executable(path: &Path, contents: &str) {
        fs::write(path, contents).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn staging_leftovers(dir: &Path) -> Vec<OsString> {
        fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .filter(|name| name.to_string_lossy().starts_with(".zag-stage"))
            .collect()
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

        let result = drive(&[input], &Options::default()).unwrap();
        assert!(Command::new(result.executable).status().unwrap().success());
    }

    #[test]
    fn drive_compiles_c_file_with_clang_and_links() {
        let (tmp, tools, log) = setup("c", 0, 0, 0);
        let input = tmp.path().join("hello.c");
        fs::write(&input, "int main(void) { return 0; }\n").unwrap();

        let result = drive_with_toolchain(std::slice::from_ref(&input), &tools).unwrap();
        assert_eq!(result.compiled_objects.len(), 1);
        assert!(!result.compiled_objects[0].exists());
        assert_eq!(result.executable, input.with_extension(""));
        let calls = fs::read_to_string(log).unwrap();
        assert!(calls.contains("-c"));
        assert!(calls.contains("zag-0.o"));
        assert!(calls.contains("-o"));
    }

    #[test]
    fn drive_compiles_rust_file_with_rustc_and_links() {
        let (tmp, tools, log) = setup("rust", 0, 0, 0);
        let input = tmp.path().join("hello.rs");
        fs::write(&input, "pub extern \"C\" fn answer() -> i32 { 42 }\n").unwrap();

        let result = drive_with_toolchain(std::slice::from_ref(&input), &tools).unwrap();
        assert_eq!(result.compiled_objects.len(), 1);
        assert!(!result.compiled_objects[0].exists());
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
        assert!(link_call.contains("zag-0.o"));
        assert!(link_call.contains("zag-1.o"));
    }

    #[test]
    fn drive_rejects_empty_input_list() {
        let (tmp, tools, _) = setup("empty", 0, 0, 0);
        assert_eq!(
            drive_with_toolchain(&[], &tools).unwrap_err().to_string(),
            "at least one input file is required"
        );
        drop(tmp);
    }

    #[test]
    fn drive_rejects_unsupported_extension_before_running_tools() {
        let (tmp, tools, log) = setup("unsupported", 0, 0, 0);
        let input = tmp.path().join("hello.txt");
        fs::write(&input, "not code\n").unwrap();
        let err = drive_with_toolchain(std::slice::from_ref(&input), &tools)
            .unwrap_err()
            .to_string();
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
                .to_string()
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
                .to_string()
                .contains("rustc failed to compile")
        );
    }

    #[test]
    fn drive_reports_link_failure() {
        let (tmp, tools, _) = setup("link-fail", 0, 1, 0);
        let input = tmp.path().join("main.c");
        fs::write(&input, "int main(void) { return 0; }\n").unwrap();
        assert_eq!(
            drive_with_toolchain(&[input], &tools)
                .unwrap_err()
                .to_string(),
            "clang linker failed: exit status: 1"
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
                .to_string()
                .contains("failed to run clang:")
        );

        let rs_input = tmp.path().join("missing.rs");
        fs::write(&rs_input, "pub fn f() {}\n").unwrap();
        assert!(
            drive_with_toolchain(&[rs_input], &tools)
                .unwrap_err()
                .to_string()
                .contains("failed to run rustc:")
        );
    }

    #[test]
    fn drive_reports_missing_linker_executable() {
        let tmp = TempDir::new("missing-linker");
        let tools = tmp.tools(&tmp.path().join("missing-clang"), &tmp.path().join("rustc"));
        let err = link(&[], &tmp.path().join("output"), &Options::default(), &tools)
            .unwrap_err()
            .to_string();
        assert!(err.contains("failed to run clang linker:"));
    }

    #[test]
    fn parse_args_splits_inputs_and_options() {
        let args = ["a.c", "-o", "out", "--target=aarch64-linux-musl", "b.rs"];
        let (inputs, options) = parse_args(args.map(Into::into).to_vec()).unwrap();
        assert_eq!(inputs, [PathBuf::from("a.c"), PathBuf::from("b.rs")]);
        assert_eq!(options.output, Some(PathBuf::from("out")));
        assert_eq!(options.target.as_deref(), Some("aarch64-linux-musl"));
    }

    #[test]
    fn parse_args_rejects_unknown_option_and_empty_target() {
        assert!(
            parse_args(["-Wall"].map(Into::into).to_vec())
                .unwrap_err()
                .to_string()
                .contains("unknown option")
        );
        assert_eq!(
            parse_args(["--target="].map(Into::into).to_vec())
                .unwrap_err()
                .to_string(),
            "--target= requires a value"
        );
    }

    #[test]
    fn drive_rejects_output_that_overwrites_an_input() {
        let (tmp, tools, log) = setup("overwrite", 0, 0, 0);
        let input = tmp.path().join("main.c");
        fs::write(&input, "").unwrap();
        let options = Options {
            output: Some(input.clone()),
            target: None,
        };
        let err = drive_with_options(&[input], &options, &tools)
            .unwrap_err()
            .to_string();
        assert!(err.contains("output already exists"));
        assert!(fs::read_to_string(log).unwrap().is_empty());
    }

    #[test]
    fn parse_args_rejects_dangling_output_flag() {
        let err = parse_args(["-o"].map(Into::into).to_vec())
            .unwrap_err()
            .to_string();
        assert_eq!(err, "-o requires a value");
    }

    #[test]
    fn drive_applies_output_and_target_to_every_tool() {
        let (tmp, tools, log) = setup("options", 0, 0, 0);
        let c_input = tmp.path().join("main.c");
        let rs_input = tmp.path().join("module.rs");
        fs::write(&c_input, "").unwrap();
        fs::write(&rs_input, "").unwrap();
        let options = Options {
            output: Some(tmp.path().join("app")),
            target: Some("aarch64-unknown-linux-musl".into()),
        };

        let result = drive_with_options(&[c_input, rs_input], &options, &tools).unwrap();
        assert_eq!(result.executable, tmp.path().join("app"));
        let calls = fs::read_to_string(log).unwrap();
        let lines: Vec<_> = calls.lines().collect();
        assert!(lines[0].starts_with("--target=aarch64-unknown-linux-musl -c"));
        assert!(lines[1].starts_with("--target aarch64-unknown-linux-musl --crate-type=lib"));
        assert!(lines[2].starts_with("--target=aarch64-unknown-linux-musl "));
        assert!(lines[2].ends_with("/a.out"));
    }

    #[test]
    fn drive_rejects_output_symlink_to_an_input() {
        let (tmp, tools, log) = setup("symlink", 0, 0, 0);
        let input = tmp.path().join("main.c");
        fs::write(&input, "").unwrap();
        let alias = tmp.path().join("alias");
        std::os::unix::fs::symlink(&input, &alias).unwrap();
        let options = Options {
            output: Some(alias),
            target: None,
        };
        let err = drive_with_options(&[input], &options, &tools)
            .unwrap_err()
            .to_string();
        assert!(err.contains("output already exists"));
        assert!(fs::read_to_string(log).unwrap().is_empty());
    }

    #[test]
    fn drive_preserves_existing_object_file() {
        let (tmp, tools, log) = setup("existing-object", 0, 0, 0);
        let input = tmp.path().join("main.c");
        fs::write(&input, "").unwrap();
        fs::write(tmp.path().join("zag-0.o"), "keep").unwrap();
        drive_with_toolchain(&[input], &tools).unwrap();
        assert_eq!(fs::read_to_string(log).unwrap().lines().count(), 2);
        assert_eq!(
            fs::read_to_string(tmp.path().join("zag-0.o")).unwrap(),
            "keep"
        );
    }

    #[test]
    fn drive_accepts_output_named_like_an_object() {
        let (tmp, tools, log) = setup("object-output", 0, 0, 0);
        let input = tmp.path().join("main.c");
        fs::write(&input, "").unwrap();
        let options = Options {
            output: Some(tmp.path().join("zag-0.o")),
            target: None,
        };
        let result = drive_with_options(&[input], &options, &tools).unwrap();
        assert_eq!(result.executable, options.output.unwrap());
        assert_eq!(fs::read_to_string(log).unwrap().lines().count(), 2);
    }

    #[test]
    fn drive_reports_uninspectable_output() {
        let (tmp, tools, log) = setup("uninspectable", 0, 0, 0);
        let input = tmp.path().join("main.c");
        fs::write(&input, "").unwrap();
        let options = Options {
            output: Some(input.join("app")),
            target: None,
        };
        let err = drive_with_options(&[input], &options, &tools)
            .unwrap_err()
            .to_string();
        assert!(err.contains("cannot inspect"));
        assert!(fs::read_to_string(log).unwrap().is_empty());
    }

    #[test]
    fn drive_links_three_c_translation_units_and_runs_them() {
        let tmp = TempDir::new("multi-tu");
        let main = tmp.path().join("main.c");
        let add = tmp.path().join("add.c");
        let twice = tmp.path().join("twice.c");
        fs::write(
            &main,
            "int add(int, int);\nint twice(int);\nint main(void) { return add(twice(20), 2) == 42 ? 0 : 1; }\n",
        )
        .unwrap();
        fs::write(&add, "int add(int a, int b) { return a + b; }\n").unwrap();
        fs::write(&twice, "int twice(int x) { return 2 * x; }\n").unwrap();

        let result = drive(&[main, add, twice], &Options::default()).unwrap();
        assert_eq!(result.compiled_objects.len(), 3);
        assert_ne!(result.compiled_objects[0], result.compiled_objects[1]);
        assert_ne!(result.compiled_objects[1], result.compiled_objects[2]);
        assert!(Command::new(&result.executable).status().unwrap().success());
    }

    #[test]
    fn drive_links_c_main_with_rust_module_and_runs_it() {
        let tmp = TempDir::new("mixed-real");
        let main = tmp.path().join("main.c");
        let module = tmp.path().join("answer.rs");
        fs::write(
            &main,
            "int answer(void);\nint main(void) { return answer() == 42 ? 0 : 1; }\n",
        )
        .unwrap();
        fs::write(
            &module,
            "#[no_mangle]\npub extern \"C\" fn answer() -> i32 { 42 }\n",
        )
        .unwrap();

        let result = drive(&[main, module], &Options::default()).unwrap();
        assert!(Command::new(&result.executable).status().unwrap().success());
    }

    #[test]
    fn every_drive_error_variant_has_a_message_and_source() {
        use std::os::unix::process::ExitStatusExt;
        let path = PathBuf::from("p");
        let status = ExitStatus::from_raw(1 << 8);
        let cases = [
            (DriveError::MissingOutputValue, "-o requires a value", false),
            (DriveError::EmptyTarget, "--target= requires a value", false),
            (
                DriveError::UnknownOption("-x".into()),
                "unknown option: -x",
                false,
            ),
            (
                DriveError::NoInputs,
                "at least one input file is required",
                false,
            ),
            (
                DriveError::UnsupportedExtension(path.clone()),
                "unsupported input extension: p",
                false,
            ),
            (
                DriveError::OutputExists(path.clone()),
                "output already exists: p",
                false,
            ),
            (
                DriveError::Inspect {
                    path: path.clone(),
                    source: io::Error::other("e"),
                },
                "cannot inspect p: e",
                true,
            ),
            (
                DriveError::Staging {
                    path: path.clone(),
                    source: io::Error::other("e"),
                },
                "cannot create staging directory p: e",
                true,
            ),
            (
                DriveError::Spawn {
                    tool: "clang",
                    source: io::Error::other("e"),
                },
                "failed to run clang: e",
                true,
            ),
            (
                DriveError::ToolFailed {
                    tool: "clang",
                    input: Some(path.clone()),
                    status,
                },
                "clang failed to compile p: exit status: 1",
                false,
            ),
            (
                DriveError::ToolFailed {
                    tool: "clang linker",
                    input: None,
                    status,
                },
                "clang linker failed: exit status: 1",
                false,
            ),
            (
                DriveError::Publish {
                    path: path.clone(),
                    source: io::Error::other("e"),
                },
                "cannot publish p: e",
                true,
            ),
            (
                DriveError::Cleanup {
                    path,
                    source: io::Error::other("e"),
                },
                "cannot remove p: e",
                true,
            ),
        ];
        for (err, message, has_source) in cases {
            assert_eq!(err.to_string(), message);
            assert_eq!(
                std::error::Error::source(&err).is_some(),
                has_source,
                "{message}"
            );
        }
    }

    #[test]
    fn drive_reports_missing_output_directory_as_staging_error() {
        let (tmp, tools, log) = setup("missing-parent", 0, 0, 0);
        let input = tmp.path().join("main.c");
        fs::write(&input, "").unwrap();
        let options = Options {
            output: Some(tmp.path().join("missing").join("app")),
            target: None,
        };
        let err = drive_with_options(&[input], &options, &tools).unwrap_err();
        assert!(matches!(err, DriveError::Staging { .. }), "got: {err}");
        assert!(fs::read_to_string(log).unwrap().is_empty());
    }

    #[test]
    fn drive_reports_destination_created_during_link() {
        let (tmp, tools, log) = setup("publish-race", 0, 0, 0);
        let input = tmp.path().join("main.c");
        fs::write(&input, "").unwrap();
        let executable = tmp.path().join("app");
        let script = format!(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> {}\nfor out do :; done\nprintf stub > \"$out\" || exit 99\ncase \" $* \" in *' -c '*) ;; *) printf rival > {} ;; esac\n",
            shell_quote(&log),
            shell_quote(&executable)
        );
        write_executable(&tools.clang, &script);
        let options = Options {
            output: Some(executable.clone()),
            target: None,
        };
        let err = drive_with_options(&[input], &options, &tools).unwrap_err();
        assert!(matches!(err, DriveError::Publish { .. }), "got: {err}");
        assert_eq!(fs::read_to_string(&executable).unwrap(), "rival");
        assert!(staging_leftovers(tmp.path()).is_empty());
    }

    #[test]
    fn drive_reports_staging_cleanup_failure_after_publishing() {
        let (tmp, tools, log) = setup("cleanup-fail", 0, 0, 0);
        let input = tmp.path().join("main.c");
        fs::write(&input, "").unwrap();
        let executable = tmp.path().join("app");
        // A read-only staging directory makes cleanup fail. Root bypasses this.
        let script = format!(
            "#!/bin/sh\nprintf '%s\\n' \"$*\" >> {}\nfor out do :; done\nprintf stub > \"$out\" || exit 99\ncase \" $* \" in *' -c '*) ;; *) chmod 555 \"$(dirname \"$out\")\" ;; esac\n",
            shell_quote(&log)
        );
        write_executable(&tools.clang, &script);
        let options = Options {
            output: Some(executable.clone()),
            target: None,
        };
        let err = drive_with_options(&[input], &options, &tools).unwrap_err();
        assert!(matches!(err, DriveError::Cleanup { .. }), "got: {err}");
        assert_eq!(fs::read_to_string(&executable).unwrap(), "stub");
        let leftovers = staging_leftovers(tmp.path());
        assert_eq!(leftovers.len(), 1);
        fs::set_permissions(
            tmp.path().join(&leftovers[0]),
            fs::Permissions::from_mode(0o755),
        )
        .unwrap();
    }
}
