//! xtask: build/CI tasks implemented in Rust (no Makefiles, no bash).
//!
//! Run via the cargo alias: `cargo xtask <task>`.
//! Current tasks:
//! - `coverage` — cargo-llvm-cov with a hard 100% floor (files, lines,
//!   regions, functions). Thin `main.rs` entry points are excluded.
//! - `ci` — fmt --check + clippy -D warnings + coverage.

use std::process::{Command, exit};

/// Thin binary entry points that only parse args and call the library.
/// Policy: all logic lives in libs; every `src/main.rs` is a thin wrapper.
const COVERAGE_IGNORE: &str = r"src/main\.rs$";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(err) = run(&args) {
        eprintln!("error: {err}");
        exit(1);
    }
}

fn run(args: &[String]) -> Result<(), String> {
    match args.first().map(String::as_str) {
        Some("coverage") => coverage(),
        Some("ci") => ci(),
        Some(task) => Err(format!("unknown task `{task}` (known: coverage, ci)")),
        None => {
            print_usage();
            Ok(())
        }
    }
}

fn print_usage() {
    println!(
        "usage: cargo xtask <task>\n\n\
         tasks:\n  \
         coverage  run cargo-llvm-cov and enforce 100% files/lines/regions/functions\n  \
         ci        fmt --check + clippy -D warnings + coverage"
    );
}

fn coverage() -> Result<(), String> {
    ensure_llvm_cov()?;
    run_cargo(&[
        "llvm-cov",
        "--workspace",
        "--all-targets",
        "--fail-under-lines=100",
        "--fail-under-regions=100",
        "--fail-under-functions=100",
        &format!("--ignore-filename-regex={COVERAGE_IGNORE}"),
    ])
}

fn ci() -> Result<(), String> {
    run_cargo(&["fmt", "--all", "--", "--check"])?;
    run_cargo(&[
        "clippy",
        "--workspace",
        "--all-targets",
        "--",
        "-D",
        "warnings",
    ])?;
    coverage()
}

/// Install cargo-llvm-cov on first use; later runs are a no-op.
fn ensure_llvm_cov() -> Result<(), String> {
    let installed = Command::new("cargo")
        .args(["llvm-cov", "--version"])
        .output()
        .map_err(|e| format!("failed to run cargo: {e}"))?
        .status
        .success();
    if installed {
        return Ok(());
    }
    println!("==> installing cargo-llvm-cov (one-time, a few minutes)");
    run_cargo(&["install", "cargo-llvm-cov", "--locked"])
}

fn run_cargo(args: &[&str]) -> Result<(), String> {
    println!("==> cargo {}", args.join(" "));
    let status = Command::new("cargo")
        .args(args)
        .status()
        .map_err(|e| format!("failed to run cargo: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("cargo {} failed", args.join(" ")))
    }
}
