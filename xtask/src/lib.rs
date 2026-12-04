//! xtask: build/CI tasks implemented in Rust (no Makefiles, no bash).
//!
//! Run via the cargo alias: `cargo xtask <task>`.
//! Current tasks:
//! - `coverage` — cargo-llvm-cov with a hard 100% floor (files, lines,
//!   regions, functions). Thin `main.rs` entry points are excluded.
//! - `ci` — fmt --check + clippy -D warnings + coverage.
//! - `clean` — remove the root `target/` and every `experiments/**/target`
//!   cargo cache. Run from the repository root.

use std::{
    ffi::OsStr,
    fmt, fs, io,
    path::{Path, PathBuf},
    process::Command,
};

/// Thin binary entry points that only parse args and call the library.
/// Policy: all logic lives in libs; every `src/main.rs` is a thin wrapper.
const COVERAGE_IGNORE: &str = r"src/main\.rs$";

/// Directory holding experiments, relative to the working directory.
const EXPERIMENTS: &str = "experiments";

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
    /// A directory needed for discovery could not be read.
    Io {
        /// Directory that could not be read.
        path: PathBuf,
        /// Underlying OS error.
        source: io::Error,
    },
}

impl fmt::Display for XtaskError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnknownTask(task) => {
                write!(f, "unknown task `{task}` (known: coverage, ci, clean)")
            }
            Self::Spawn { args, source } => {
                write!(f, "failed to run cargo {args}: {source}")
            }
            Self::CargoFailed { args } => write!(f, "cargo {args} failed"),
            Self::Io { path, source } => {
                write!(f, "failed to read {}: {source}", path.display())
            }
        }
    }
}

impl std::error::Error for XtaskError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Spawn { source, .. } | Self::Io { source, .. } => Some(source),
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
        Some("clean") => clean(),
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
         ci        fmt --check + clippy -D warnings + coverage\n  \
         clean     remove target/ and experiments/**/target caches"
    );
}

fn coverage() -> Result<(), XtaskError> {
    ensure_llvm_cov()?;
    let ignore = format!("--ignore-filename-regex={COVERAGE_IGNORE}");
    run_cargo(&[
        "llvm-cov",
        "--workspace",
        "--all-targets",
        "--fail-uncovered-lines=0",
        "--fail-uncovered-regions=0",
        "--fail-uncovered-functions=0",
        ignore.as_str(),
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

/// Cleans the root workspace, then each experiment cache by `--target-dir`.
///
/// Targets are discovered before anything is deleted, so a discovery failure
/// removes nothing. Experiment sub-workspaces are not loaded; `--target-dir`
/// is passed from the root workspace instead.
fn clean() -> Result<(), XtaskError> {
    let experiment_targets = experiment_targets(Path::new(EXPERIMENTS))?;
    run_cargo(&["clean"])?;
    for target in &experiment_targets {
        run_cargo(&[
            OsStr::new("clean"),
            OsStr::new("--target-dir"),
            target.as_os_str(),
        ])?;
    }
    Ok(())
}

/// Finds cargo target caches under `root`: directories named `target` that
/// contain a `CACHEDIR.TAG`. The tag keeps source modules such as `src/target`
/// out of the result.
///
/// Matches are not descended into. Symlinks are not followed. Entries that
/// cannot be read are skipped silently. A missing `root` yields no targets.
/// The result is sorted.
fn experiment_targets(root: &Path) -> Result<Vec<PathBuf>, XtaskError> {
    let mut found = Vec::new();
    if !root.exists() {
        return Ok(found);
    }
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let entries = fs::read_dir(&dir).map_err(|source| XtaskError::Io { path: dir, source })?;
        for entry in entries.flatten() {
            if !entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                continue;
            }
            let path = entry.path();
            if entry.file_name() == "target" && path.join("CACHEDIR.TAG").is_file() {
                found.push(path);
            } else {
                pending.push(path);
            }
        }
    }
    found.sort();
    Ok(found)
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

fn run_cargo<S: AsRef<OsStr>>(args: &[S]) -> Result<(), XtaskError> {
    let joined = args
        .iter()
        .map(|arg| arg.as_ref().to_string_lossy())
        .collect::<Vec<_>>()
        .join(" ");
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
