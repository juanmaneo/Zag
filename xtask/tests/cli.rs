//! Exercises xtask's CLI using a fake `cargo` executable on `PATH`.

use std::{
    fs,
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    process::{Command, Output},
};

/// Logs every invocation; exits 1 when the joined args equal one of the
/// newline-separated lines in `$FAKE_FAIL` (whole-line, fixed-string match).
const FAKE_CARGO: &str = "#!/bin/sh\n\
printf '%s\\n' \"$*\" >> \"$FAKE_LOG\" || exit 2\n\
while IFS= read -r line; do\n\
    if [ \"$*\" = \"$line\" ]; then exit 1; fi\n\
done <<EOF\n$FAKE_FAIL\nEOF\n";
const NEVER: &str = "no-such-call";
const LLVM_COV_ALL: &str = "llvm-cov --workspace --all-targets --fail-uncovered-lines=0 --fail-uncovered-regions=0 --fail-uncovered-functions=0 --ignore-filename-regex=src/main\\.rs$";

struct Sandbox {
    bin_dir: PathBuf,
    log: PathBuf,
}

fn sandbox(name: &str, with_cargo: bool) -> Sandbox {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    let bin_dir = root.join("bin");
    fs::create_dir_all(&bin_dir).expect("create sandbox bin dir");
    let log = root.join("log");
    fs::write(&log, "").expect("reset log");
    if with_cargo {
        let cargo = bin_dir.join("cargo");
        fs::write(&cargo, FAKE_CARGO).expect("write fake cargo");
        fs::set_permissions(&cargo, fs::Permissions::from_mode(0o755)).expect("chmod fake cargo");
    }
    Sandbox { bin_dir, log }
}

fn xtask(sandbox: &Sandbox, fail_on: &str, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_xtask"))
        .args(args)
        .env("PATH", &sandbox.bin_dir)
        .env("FAKE_LOG", &sandbox.log)
        .env("FAKE_FAIL", fail_on)
        .output()
        .expect("spawn xtask")
}

fn calls(sandbox: &Sandbox) -> Vec<String> {
    fs::read_to_string(&sandbox.log)
        .expect("read log")
        .lines()
        .map(str::to_owned)
        .collect()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

#[test]
fn no_task_prints_usage() {
    let sandbox = sandbox("usage", true);
    let output = xtask(&sandbox, NEVER, &[]);
    assert!(output.status.success(), "no task must succeed");
    assert!(String::from_utf8_lossy(&output.stdout).contains("usage: cargo xtask"));
}

#[test]
fn unknown_task_fails() {
    let sandbox = sandbox("unknown", true);
    let output = xtask(&sandbox, NEVER, &["bogus"]);
    assert!(!output.status.success(), "unknown task must fail");
    assert!(stderr(&output).contains("unknown task `bogus`"));
}

#[test]
fn coverage_enforces_100_percent_everywhere() {
    let sandbox = sandbox("coverage", true);
    let output = xtask(&sandbox, NEVER, &["coverage"]);
    assert!(
        output.status.success(),
        "coverage must succeed: {}",
        stderr(&output)
    );
    let recorded = calls(&sandbox);
    assert_eq!(recorded[0], "llvm-cov --version");
    assert_eq!(recorded[1], LLVM_COV_ALL);
}

#[test]
fn coverage_installs_llvm_cov_when_missing() {
    let sandbox = sandbox("install", true);
    let output = xtask(&sandbox, "llvm-cov --version", &["coverage"]);
    assert!(
        output.status.success(),
        "install path must succeed: {}",
        stderr(&output)
    );
    assert!(
        calls(&sandbox)
            .iter()
            .any(|call| call == "install cargo-llvm-cov --locked")
    );
}

#[test]
fn coverage_install_failure_is_reported() {
    let sandbox = sandbox("install-fail", true);
    let fail = "llvm-cov --version\ninstall cargo-llvm-cov --locked";
    let output = xtask(&sandbox, fail, &["coverage"]);
    assert!(!output.status.success(), "failing install must fail");
    assert!(stderr(&output).contains("cargo install cargo-llvm-cov --locked failed"));
}

#[test]
fn coverage_failure_is_reported() {
    let sandbox = sandbox("cov-fail", true);
    let output = xtask(&sandbox, LLVM_COV_ALL, &["coverage"]);
    assert!(!output.status.success(), "failing llvm-cov must fail");
    assert!(stderr(&output).contains("cargo llvm-cov"));
}

#[test]
fn ci_runs_fmt_clippy_then_coverage() {
    let sandbox = sandbox("ci", true);
    let output = xtask(&sandbox, NEVER, &["ci"]);
    assert!(
        output.status.success(),
        "ci must succeed: {}",
        stderr(&output)
    );
    let recorded = calls(&sandbox);
    assert_eq!(recorded[0], "fmt --all -- --check");
    assert_eq!(
        recorded[1],
        "clippy --workspace --all-targets -- -D warnings"
    );
    assert_eq!(recorded[3], LLVM_COV_ALL);
}

#[test]
fn ci_stops_when_fmt_fails() {
    let sandbox = sandbox("ci-fmt", true);
    let output = xtask(&sandbox, "fmt --all -- --check", &["ci"]);
    assert!(!output.status.success(), "fmt failure must fail ci");
    assert_eq!(
        calls(&sandbox).len(),
        1,
        "nothing may run after fmt failure"
    );
}

#[test]
fn ci_stops_when_clippy_fails() {
    let sandbox = sandbox("ci-clippy", true);
    let output = xtask(
        &sandbox,
        "clippy --workspace --all-targets -- -D warnings",
        &["ci"],
    );
    assert!(!output.status.success(), "clippy failure must fail ci");
    assert_eq!(
        calls(&sandbox).len(),
        2,
        "coverage must not run after clippy failure"
    );
}

#[test]
fn missing_cargo_is_a_spawn_error_in_version_probe() {
    let sandbox = sandbox("no-cargo-cov", false);
    let output = xtask(&sandbox, NEVER, &["coverage"]);
    assert!(!output.status.success(), "missing cargo must fail");
    assert!(stderr(&output).contains("failed to run cargo llvm-cov --version"));
}

#[test]
fn missing_cargo_is_a_spawn_error_in_ci() {
    let sandbox = sandbox("no-cargo-ci", false);
    let output = xtask(&sandbox, NEVER, &["ci"]);
    assert!(!output.status.success(), "missing cargo must fail");
    assert!(stderr(&output).contains("failed to run cargo fmt"));
}
