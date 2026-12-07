use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

mod common;

use zag_driver::{DriveError, DriveResult, Options, Toolchain, drive_with_options, parse_args};

static NEXT_ID: AtomicUsize = AtomicUsize::new(0);
struct Fixture {
    dir: PathBuf,
    tools: Toolchain,
    log: PathBuf,
}

fn write_stub(path: &Path, log: &Path, body: &str) {
    let script = format!(
        "#!/bin/sh\nprintf '%s\\n' \"$*\" >> '{}'\nfor out do :; done\n{body}\n",
        log.display()
    );
    common::write_script(path, &script);
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

impl Fixture {
    fn new(label: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "zag-driver-safety-{label}-{}-{}",
            std::process::id(),
            NEXT_ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        let log = dir.join("calls.log");
        fs::write(&log, "").unwrap();
        let clang = dir.join("clang");
        let rustc = dir.join("rustc");
        // Successful tools write their `-o` target so publishing has something to link.
        write_stub(&clang, &log, "printf stub > \"$out\"; exit 0");
        write_stub(&rustc, &log, "printf stub > \"$out\"; exit 0");
        Self {
            dir,
            tools: Toolchain { clang, rustc },
            log,
        }
    }

    fn failing_clang(self) -> Self {
        write_stub(&self.tools.clang, &self.log, "exit 1");
        self
    }

    fn input(&self, name: &str, contents: &str) -> PathBuf {
        let path = self.dir.join(name);
        fs::write(&path, contents).unwrap();
        path
    }

    fn calls(&self) -> String {
        fs::read_to_string(&self.log).unwrap()
    }

    fn staging_leftovers(&self) -> Vec<String> {
        fs::read_dir(&self.dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with(".zag-stage"))
            .collect()
    }

    fn drive(&self, inputs: &[PathBuf], output: Option<&Path>) -> Result<DriveResult, DriveError> {
        let options = Options {
            output: output.map(Path::to_path_buf),
            target: None,
            ..Options::default()
        };
        drive_with_options(inputs, &options, &self.tools)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        // Best-effort temp cleanup; failure must not mask test results.
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn existing_output_symlink_to_input_is_rejected() {
    let fx = Fixture::new("exe-symlink");
    let input = fx.input("main.c", "original");
    let executable = fx.dir.join("app");
    symlink(&input, &executable).unwrap();

    let err = fx
        .drive(std::slice::from_ref(&input), Some(&executable))
        .unwrap_err();

    assert!(matches!(err, DriveError::OutputExists(_)), "got: {err}");
    assert!(fx.calls().is_empty(), "no tool may run");
    assert_eq!(fs::read_to_string(input).unwrap(), "original");
}

#[test]
fn existing_output_hardlink_to_input_is_rejected() {
    let fx = Fixture::new("exe-hardlink");
    let input = fx.input("main.c", "original");
    let executable = fx.dir.join("app");
    fs::hard_link(&input, &executable).unwrap();

    let err = fx
        .drive(std::slice::from_ref(&input), Some(&executable))
        .unwrap_err();

    assert!(matches!(err, DriveError::OutputExists(_)), "got: {err}");
    assert!(fx.calls().is_empty(), "no tool may run");
    assert_eq!(fs::read_to_string(input).unwrap(), "original");
}

#[test]
fn existing_output_file_is_never_overwritten() {
    let fx = Fixture::new("exe-existing");
    let input = fx.input("main.c", "");
    let executable = fx.input("app", "keep");

    let err = fx.drive(&[input], Some(&executable)).unwrap_err();

    assert!(matches!(err, DriveError::OutputExists(_)), "got: {err}");
    assert!(fx.calls().is_empty(), "no tool may run");
    assert_eq!(fs::read_to_string(executable).unwrap(), "keep");
}

#[test]
fn stale_object_symlink_is_ignored_and_not_written_through() {
    let fx = Fixture::new("dangling-object");
    let input = fx.input("main.c", "");
    let victim = fx.dir.join("victim");
    symlink(&victim, fx.dir.join("zag-0.o")).unwrap();

    fx.drive(&[input], None).unwrap();

    assert_eq!(fx.calls().lines().count(), 2, "compile and link run");
    assert!(!victim.exists(), "symlink target must not be created");
    assert!(fs::symlink_metadata(fx.dir.join("zag-0.o")).is_ok());
}

#[test]
fn unsupported_extension_rejects_mixed_inputs_before_any_tool_runs() {
    let fx = Fixture::new("bad-extension");
    let c_input = fx.input("main.c", "");
    let bad = fx.input("notes.txt", "");

    let err = fx.drive(&[c_input, bad], None).unwrap_err();

    assert!(
        matches!(err, DriveError::UnsupportedExtension(_)),
        "got: {err}"
    );
    assert!(fx.calls().is_empty(), "no tool may run");
}

#[test]
fn same_basename_mixed_inputs_use_distinct_objects_and_preserve_sources() {
    let fx = Fixture::new("same-basename");
    let c_input = fx.input("main.c", "c-source");
    let rust_input = fx.input("main.rs", "rust-source");

    let result = fx
        .drive(&[c_input.clone(), rust_input.clone()], None)
        .unwrap();

    assert_eq!(result.compiled_objects.len(), 2);
    assert_ne!(result.compiled_objects[0], result.compiled_objects[1]);
    assert_eq!(result.executable, fx.dir.join("main"));
    assert!(result.executable.exists());
    assert_eq!(fs::read_to_string(c_input).unwrap(), "c-source");
    assert_eq!(fs::read_to_string(rust_input).unwrap(), "rust-source");
    assert_eq!(
        fx.calls().lines().count(),
        3,
        "compile both inputs and link"
    );
    assert!(fx.staging_leftovers().is_empty(), "staging must be removed");
}

#[test]
fn failed_compile_leaves_no_output_or_staging() {
    let fx = Fixture::new("compile-fail").failing_clang();
    let input = fx.input("main.c", "");
    let executable = fx.dir.join("app");

    let err = fx.drive(&[input], Some(&executable)).unwrap_err();

    assert!(
        matches!(err, DriveError::ToolFailed { tool: "clang", .. }),
        "got: {err}"
    );
    assert!(std::error::Error::source(&err).is_none());
    assert!(err.to_string().starts_with("clang failed to compile "));
    assert!(!executable.exists(), "no partial output may be published");
    assert!(fx.staging_leftovers().is_empty(), "staging must be removed");
}

#[test]
fn destination_created_during_link_is_not_overwritten() {
    let fx = Fixture::new("publish-race");
    let input = fx.input("main.c", "");
    let executable = fx.dir.join("app");
    write_stub(
        &fx.tools.clang,
        &fx.log,
        &format!(
            "printf stub > \"$out\"; case \" $* \" in *' -c '*) ;; *) printf rival > '{}' ;; esac",
            executable.display()
        ),
    );
    let err = fx.drive(&[input], Some(&executable)).unwrap_err();
    assert!(
        matches!(err, DriveError::Publish { ref source, .. } if source.kind() == std::io::ErrorKind::AlreadyExists),
        "publication must reject a competing output: {err}"
    );
    assert!(err.to_string().starts_with("cannot publish "));
    assert_eq!(
        fs::read_to_string(executable).unwrap(),
        "rival",
        "competing output must survive"
    );
    assert!(fx.staging_leftovers().is_empty(), "staging must be removed");
}

#[test]
fn failed_link_removes_partial_output_and_preserves_status() {
    let fx = Fixture::new("link-failure");
    let input = fx.input("main.c", "");
    let executable = fx.dir.join("app");
    write_stub(
        &fx.tools.clang,
        &fx.log,
        "printf partial > \"$out\"; case \" $* \" in *' -c '*) exit 0 ;; *) exit 42 ;; esac",
    );
    let err = fx.drive(&[input], Some(&executable)).unwrap_err();
    assert!(
        matches!(err, DriveError::ToolFailed { tool: "clang linker", status, .. } if status.code() == Some(42)),
        "link exit status must be preserved: {err}"
    );
    assert!(
        !executable.exists(),
        "partial executable must not be published"
    );
    assert!(fx.staging_leftovers().is_empty(), "staging must be removed");
}

#[test]
fn missing_output_directory_is_reported_as_staging_error() {
    let fx = Fixture::new("missing-parent");
    let input = fx.input("main.c", "");
    let executable = fx.dir.join("missing").join("app");

    let err = fx.drive(&[input], Some(&executable)).unwrap_err();

    assert!(
        matches!(&err, DriveError::Staging { source, .. } if source.kind() == std::io::ErrorKind::NotFound),
        "got: {err}"
    );
    assert!(
        err.to_string()
            .starts_with("cannot create staging directory ")
    );
    assert!(std::error::Error::source(&err).is_some());
    assert!(fx.calls().is_empty(), "no tool may run");
}

#[test]
fn leftover_staging_directory_is_never_reused() {
    let fx = Fixture::new("leftover-stage");
    let input = fx.input("main.c", "");
    let executable = fx.dir.join("app");
    let leftover = fx
        .dir
        .join(format!(".zag-stage-{}-app", std::process::id()));
    fs::create_dir(&leftover).unwrap();
    fs::write(leftover.join("keep"), "keep").unwrap();

    let err = fx.drive(&[input], Some(&executable)).unwrap_err();

    assert!(
        matches!(&err, DriveError::Staging { source, .. } if source.kind() == std::io::ErrorKind::AlreadyExists),
        "got: {err}"
    );
    assert!(fx.calls().is_empty(), "no tool may run");
    assert_eq!(fs::read_to_string(leftover.join("keep")).unwrap(), "keep");
    assert!(!executable.exists(), "no output may be published");
}

#[test]
fn cleanup_failure_keeps_published_executable_and_reports_staging() {
    if common::rerun_unprivileged("cleanup_failure_keeps_published_executable_and_reports_staging")
    {
        return;
    }
    let fx = Fixture::new("cleanup-fail");
    let input = fx.input("main.c", "");
    let executable = fx.dir.join("app");
    // A read-only staging directory lets linking and publishing succeed but
    // makes removing its contents fail. Root bypasses this, so run as non-root.
    write_stub(
        &fx.tools.clang,
        &fx.log,
        "printf stub > \"$out\"; case \" $* \" in *' -c '*) ;; *) chmod 555 \"$(dirname \"$out\")\" ;; esac",
    );

    let err = fx.drive(&[input], Some(&executable)).unwrap_err();

    assert!(matches!(err, DriveError::Cleanup { .. }), "got: {err}");
    assert!(err.to_string().starts_with("cannot remove "));
    assert!(std::error::Error::source(&err).is_some());
    assert_eq!(
        fs::read_to_string(&executable).unwrap(),
        "stub",
        "published executable must remain"
    );
    let leftovers = fx.staging_leftovers();
    assert_eq!(
        leftovers.len(),
        1,
        "staging remains for the user to inspect"
    );
    fs::set_permissions(
        fx.dir.join(&leftovers[0]),
        fs::Permissions::from_mode(0o755),
    )
    .unwrap();
}

#[test]
fn uninspectable_output_path_is_reported_with_source() {
    let fx = Fixture::new("not-a-dir");
    let input = fx.input("main.c", "");
    let blocker = fx.input("blocker", "file");
    let executable = blocker.join("app");

    let err = fx.drive(&[input], Some(&executable)).unwrap_err();

    assert!(matches!(err, DriveError::Inspect { .. }), "got: {err}");
    assert!(std::error::Error::source(&err).is_some());
    assert!(fx.calls().is_empty(), "no tool may run");
}

#[test]
fn target_is_forwarded_to_clang_and_rustc() {
    let fx = Fixture::new("target");
    let c_input = fx.input("main.c", "");
    let rust_input = fx.input("module.rs", "");
    let options = Options {
        output: Some(fx.dir.join("app")),
        target: Some("aarch64-unknown-linux-musl".into()),
        ..Options::default()
    };

    drive_with_options(&[c_input, rust_input], &options, &fx.tools).unwrap();

    let calls = fx.calls();
    let lines: Vec<&str> = calls.lines().collect();
    assert_eq!(lines.len(), 3, "compile C, compile Rust, link: {calls}");
    assert!(lines[0].starts_with("--target=aarch64-unknown-linux-musl -c "));
    assert!(lines[1].starts_with("--target aarch64-unknown-linux-musl --crate-type=lib "));
    assert!(lines[2].starts_with("--target=aarch64-unknown-linux-musl "));
}

#[test]
fn missing_compiler_is_reported_as_spawn_error() {
    let mut fx = Fixture::new("missing-clang");
    fx.tools.clang = fx.dir.join("no-such-clang");
    let input = fx.input("main.c", "");
    let executable = fx.dir.join("app");

    let err = fx.drive(&[input], Some(&executable)).unwrap_err();

    assert!(
        matches!(&err, DriveError::Spawn { tool: "clang", source } if source.kind() == std::io::ErrorKind::NotFound),
        "got: {err}"
    );
    assert!(err.to_string().starts_with("failed to run clang: "));
    assert!(!executable.exists(), "no output may be published");
    assert!(fx.staging_leftovers().is_empty(), "staging must be removed");
}

#[test]
fn cli_rejects_linker_flags_that_rustc_passes_to_cc() {
    let err = parse_args(vec!["-m64".into()]).unwrap_err();

    assert!(
        matches!(&err, DriveError::UnknownOption(option) if option == "-m64"),
        "got: {err}"
    );
}

#[test]
fn cli_linker_mode_forwards_rustc_arguments_to_clang() {
    let fx = Fixture::new("linker-mode");
    let output = fx.dir.join("app");
    let result = Command::new(env!("CARGO_BIN_EXE_zag-driver"))
        .args(["linker", "-m64", "-Wl,--as-needed", "-o"])
        .arg(&output)
        .env("PATH", &fx.dir)
        .output()
        .unwrap();

    assert!(
        result.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert!(output.exists());
    assert_eq!(
        fx.calls(),
        format!("-m64 -Wl,--as-needed -o {}\n", output.display())
    );
}
