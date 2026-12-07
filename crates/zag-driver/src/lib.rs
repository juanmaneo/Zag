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
use std::os::unix::ffi::{OsStrExt, OsStringExt};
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
    /// Header search directories (`-I`), forwarded to clang when compiling C.
    pub include_dirs: Vec<PathBuf>,
}

/// Errors from argument parsing and driving.
#[derive(Debug)]
pub enum DriveError {
    MissingOutputValue,
    MissingIncludeDirectory,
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
            Self::MissingIncludeDirectory => write!(f, "-I requires a directory"),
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
        } else if let Some(rest) = arg.as_bytes().strip_prefix(b"-I") {
            let dir = if rest.is_empty() {
                args.next().ok_or(DriveError::MissingIncludeDirectory)?
            } else {
                OsString::from_vec(rest.to_vec())
            };
            if dir.is_empty() {
                return Err(DriveError::MissingIncludeDirectory);
            }
            options.include_dirs.push(PathBuf::from(dir));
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

/// Result of dispatching one command-line invocation.
#[derive(Debug, PartialEq, Eq)]
pub enum CliResult {
    /// The source driver linked this executable.
    Linked(PathBuf),
    /// Rustc linker arguments were forwarded to Clang.
    Linker,
}

/// Dispatch the driver CLI using the default toolchain.
pub fn run_cli(args: Vec<OsString>) -> Result<CliResult, DriveError> {
    run_cli_with_toolchain(args, &Toolchain::default())
}

/// Dispatch the driver CLI using an explicit toolchain.
pub fn run_cli_with_toolchain(
    args: Vec<OsString>,
    tools: &Toolchain,
) -> Result<CliResult, DriveError> {
    if args.first().is_some_and(|arg| arg == "linker") {
        linker_with_toolchain(&args[1..], tools)?;
        Ok(CliResult::Linker)
    } else {
        let (inputs, options) = parse_args(args)?;
        let result = drive_with_options(&inputs, &options, tools)?;
        Ok(CliResult::Linked(result.executable))
    }
}

/// Forward rustc's linker arguments unchanged to Clang.
pub fn linker_with_toolchain(args: &[OsString], tools: &Toolchain) -> Result<(), DriveError> {
    let mut command = Command::new(&tools.clang);
    command.args(args);
    run(command, "clang linker", None)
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
    for dir in &options.include_dirs {
        command.arg("-I").arg(dir);
    }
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
