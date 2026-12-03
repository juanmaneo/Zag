//! xtask: build/CI tasks implemented in Rust (no Makefiles, no bash).
//!
//! Run via the cargo alias: `cargo xtask <task>`.
//! Current tasks:
//! - `coverage` — cargo-llvm-cov with a hard 100% floor (files, lines,
//!   regions, functions). Thin `main.rs` entry points are excluded.
//! - `ci` — fmt --check + clippy -D warnings + coverage.

use std::{fmt, io, process::Command};

/// Thin binary entry points that only parse args and call the library.
/// Policy: all logic lives in libs; every `src/main.rs` is a thin wrapper.
const COVERAGE_IGNORE: &str = r"src/main\.rs$";

/// Failure of an xtask task.
#[derive(Debug)]
#[non_exhaustive]
pub enum XtaskError {
    /// The task name is not known.
    UnknownTask(String),
    /// `cargo` could not be spawned.
    Spawn {
        /// Arguments given to cargo.
        args: String,
        /// Underlying OS error.
        source: io::Error,
    },
    /// `cargo` ran and exited unsuccessfully.
    CargoFailed {
        /// Arguments given to cargo.
        args: String,
    },
}

impl fmt::Display for XtaskError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownTask(task) => {
                write!(f, "unknown task `{task}` (known: coverage, ci)")
            }
            Self::Spawn { args, source } => {
                write!(f, "failed to run cargo {args}: {source}")
            }
            Self::CargoFailed { args } => write!(f, "cargo {args} failed"),
        }
    }
}

impl std::error::Error for XtaskError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Spawn { source, .. } => Some(source),
            Self::UnknownTask(_) | Self::CargoFailed { .. } => None,
        }
    }
}

/// Runs the task named by the first argument; prints usage when none is given.
///
/// # Errors
/// Returns [`XtaskError`] for an unknown task, or when a cargo invocation
/// cannot be spawned or fails.
pub fn run(args: &[String]) -> Result<(), XtaskError> {
    match args.first().map(String::as_str) {
        Some("coverage") => coverage(),
        Some("ci") => ci(),
        Some(task) => Err(XtaskError::UnknownTask(task.to_owned())),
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

fn coverage() -> Result<(), XtaskError> {
    ensure_llvm_cov()?;
    run_cargo(&[
        "llvm-cov",
        "--workspace",
        "--all-targets",
        "--fail-uncovered-lines=0",
        "--fail-uncovered-regions=0",
        "--fail-uncovered-functions=0",
        &format!("--ignore-filename-regex={COVERAGE_IGNORE}"),
    ])
}

fn ci() -> Result<(), XtaskError> {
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
fn ensure_llvm_cov() -> Result<(), XtaskError> {
    let installed = Command::new("cargo")
        .args(["llvm-cov", "--version"])
        .output()
        .map_err(|source| XtaskError::Spawn {
            args: "llvm-cov --version".to_owned(),
            source,
        })?
        .status
        .success();
    if installed {
        return Ok(());
    }
    println!("==> installing cargo-llvm-cov (one-time, a few minutes)");
    run_cargo(&["install", "cargo-llvm-cov", "--locked"])
}

fn run_cargo(args: &[&str]) -> Result<(), XtaskError> {
    let joined = args.join(" ");
    println!("==> cargo {joined}");
    let status = Command::new("cargo")
        .args(args)
        .status()
        .map_err(|source| XtaskError::Spawn {
            args: joined.clone(),
            source,
        })?;
    if status.success() {
        Ok(())
    } else {
        Err(XtaskError::CargoFailed { args: joined })
    }
}
