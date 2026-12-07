mod common;

use std::ffi::OsString;
use std::fs;
use std::io;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};
use std::sync::atomic::{AtomicUsize, Ordering};

use zag_driver::{
    CliResult, DriveError, Options, Toolchain, banner, drive, drive_with_options,
    drive_with_toolchain, parse_args, run_cli, run_cli_with_toolchain,
};

static NEXT_ID: AtomicUsize = AtomicUsize::new(0);
struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "zag-driver-{label}-{}-{}",
            std::process::id(),
            NEXT_ID.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&path).unwrap();
        Self { path }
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
    common::write_script(path, contents);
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
    let rustc = tmp.path().join("rustc");
    write_executable(
        &rustc,
        "#!/bin/sh\nfor out do :; done\nprintf stub > \"$out\"\n",
    );
    let tools = tmp.tools(&tmp.path().join("missing-clang"), &rustc);
    let input = tmp.path().join("input.rs");
    fs::write(&input, "").unwrap();
    let err = drive_with_toolchain(&[input], &tools)
        .unwrap_err()
        .to_string();
    assert!(err.contains("failed to run clang linker:"));
}

#[test]
fn linker_forwards_rustc_arguments_without_parsing_or_rewriting() {
    use std::os::unix::ffi::{OsStrExt, OsStringExt};

    let tmp = TempDir::new("linker-forward");
    let log = tmp.path().join("argv.log");
    let clang = tmp.path().join("clang");
    write_executable(
        &clang,
        &format!("#!/bin/sh\nprintf '%s\\0' \"$@\" > {}\n", shell_quote(&log)),
    );
    let args = vec![
        "-m64".into(),
        "-Wl,--as-needed".into(),
        "-lgcc_s".into(),
        "-o".into(),
        "binary with spaces".into(),
        OsString::from_vec(b"arg\xff".to_vec()),
    ];

    let mut cli_args = vec![OsString::from("linker")];
    cli_args.extend(args.iter().cloned());
    assert_eq!(
        run_cli_with_toolchain(cli_args, &tmp.tools(&clang, &clang)).unwrap(),
        CliResult::Linker
    );

    let mut expected = Vec::new();
    for arg in &args {
        expected.extend_from_slice(arg.as_os_str().as_bytes());
        expected.push(0);
    }
    assert_eq!(fs::read(log).unwrap(), expected);
}

#[test]
fn linker_uses_the_default_clang_toolchain() {
    let tmp = TempDir::new("linker-default");
    let source = tmp.path().join("main.c");
    let output = tmp.path().join("app");
    fs::write(&source, "int main(void) { return 0; }\n").unwrap();
    assert_eq!(
        run_cli(
            [
                "linker".into(),
                "-x".into(),
                "c".into(),
                source.clone().into_os_string(),
                "-o".into(),
                output.clone().into_os_string(),
            ]
            .into()
        )
        .unwrap(),
        CliResult::Linker
    );

    assert!(Command::new(output).status().unwrap().success());
}

#[test]
fn linker_reports_clang_failure() {
    let (tmp, tools, _) = setup("linker-failure", 0, 1, 0);
    let err = run_cli_with_toolchain(
        vec![
            "linker".into(),
            "-o".into(),
            tmp.path().join("app").into_os_string(),
        ],
        &tools,
    )
    .unwrap_err();
    assert!(matches!(
        err,
        DriveError::ToolFailed {
            tool: "clang linker",
            input: None,
            ..
        }
    ));
    assert_eq!(err.to_string(), "clang linker failed: exit status: 1");
}

#[test]
fn cli_source_mode_returns_the_linked_executable() {
    let (tmp, tools, _) = setup("cli-source", 0, 0, 0);
    let input = tmp.path().join("main.c");
    let output = tmp.path().join("app");
    fs::write(&input, "").unwrap();

    let result = run_cli_with_toolchain(
        vec![
            input.into_os_string(),
            "-o".into(),
            output.clone().into_os_string(),
        ],
        &tools,
    )
    .unwrap();

    assert_eq!(result, CliResult::Linked(output));
}

#[test]
fn cli_source_mode_propagates_parse_and_drive_errors() {
    let (tmp, tools, log) = setup("cli-errors", 0, 0, 0);

    let parse_error = run_cli_with_toolchain(vec!["-unknown".into()], &tools).unwrap_err();
    assert!(matches!(parse_error, DriveError::UnknownOption(_)));

    let drive_error = run_cli_with_toolchain(Vec::new(), &tools).unwrap_err();
    assert!(matches!(drive_error, DriveError::NoInputs));
    assert!(fs::read_to_string(log).unwrap().is_empty());
    drop(tmp);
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
fn include_directories_parse_in_order_and_preserve_non_utf8() {
    use std::os::unix::ffi::OsStringExt;
    let non_utf8 = OsString::from_vec(b"-Ibad\xff".to_vec());
    let (inputs, options) = parse_args(vec![
        "a.c".into(),
        "-I".into(),
        "first dir".into(),
        "-Isecond".into(),
        non_utf8,
    ])
    .unwrap();
    assert_eq!(inputs, [PathBuf::from("a.c")]);
    assert_eq!(
        options.include_dirs,
        [
            PathBuf::from("first dir"),
            PathBuf::from("second"),
            PathBuf::from(OsString::from_vec(b"bad\xff".to_vec()))
        ]
    );
}

#[test]
fn include_directory_requires_a_nonempty_value() {
    for args in [
        vec![OsString::from("-I")],
        vec![OsString::from("-I"), OsString::new()],
    ] {
        let error = parse_args(args).unwrap_err();
        assert!(matches!(error, DriveError::MissingIncludeDirectory));
        assert_eq!(error.to_string(), "-I requires a directory");
        assert!(std::error::Error::source(&error).is_none());
    }
}

#[test]
fn include_directories_apply_only_to_c_compilation() {
    let tmp = TempDir::new("include-forward");
    let log = tmp.path().join("argv.log");
    let stub = tmp.path().join("compiler");
    write_executable(
        &stub,
        &format!(
            "#!/bin/sh\nprintf '%s\\0' \"$@\" '' >> {} || exit 99\nfor out do :; done\nprintf stub > \"$out\"\n",
            shell_quote(&log)
        ),
    );
    let tools = tmp.tools(&stub, &stub);
    let dirs = vec![PathBuf::from("first dir"), PathBuf::from("second")];
    let options = Options {
        include_dirs: dirs,
        output: Some(tmp.path().join("app")),
        ..Options::default()
    };
    let [a, b, c] = ["a.c", "b.rs", "c.c"].map(|name| tmp.path().join(name));
    let result = drive_with_options(&[a.clone(), b.clone(), c.clone()], &options, &tools)
        .expect("the stub tools should compile and link");
    let [obj_a, obj_b, obj_c] = result.compiled_objects.as_slice() else {
        panic!("expected one object per input");
    };
    let linked = obj_a.with_file_name("a.out");
    let calls = fs::read(log).expect("the stub tools should record their arguments");
    let expected = [
        format!(
            "-I\0first dir\0-I\0second\0-c\0{}\0-o\0{}\0\0",
            a.display(),
            obj_a.display()
        ),
        format!(
            "--crate-type=lib\0--emit=obj\0{}\0-o\0{}\0\0",
            b.display(),
            obj_b.display()
        ),
        format!(
            "-I\0first dir\0-I\0second\0-c\0{}\0-o\0{}\0\0",
            c.display(),
            obj_c.display()
        ),
        format!(
            "{}\0{}\0{}\0-o\0{}\0\0",
            obj_a.display(),
            obj_b.display(),
            obj_c.display(),
            linked.display()
        ),
    ];
    assert_eq!(
        calls,
        expected.concat().as_bytes(),
        "only C compilation should receive the ordered include arguments"
    );
}

#[test]
fn include_flag_consumes_the_next_argument_verbatim() {
    let parsed = parse_args(["a.c", "-I", "-o", "out"].map(Into::into).to_vec())
        .expect("-I should accept an option-looking directory");
    assert_eq!(
        parsed,
        (
            vec![PathBuf::from("a.c"), PathBuf::from("out")],
            Options {
                include_dirs: vec![PathBuf::from("-o")],
                ..Options::default()
            },
        ),
        "-I should consume -o as a directory, not as an output flag"
    );
}

#[test]
fn include_directories_work_with_real_clang() {
    let tmp = TempDir::new("include-real");
    let first = tmp.path().join("first headers");
    let second = tmp.path().join("second");
    fs::create_dir(&first).unwrap();
    fs::create_dir(&second).unwrap();
    fs::write(first.join("answer.h"), "#define ANSWER 42\n").unwrap();
    fs::write(second.join("answer.h"), "#define ANSWER 0\n").unwrap();
    let source = tmp.path().join("main.c");
    fs::write(
        &source,
        "#include <answer.h>\nint main(void) { return ANSWER != 42; }\n",
    )
    .unwrap();
    let output = tmp.path().join("app");
    let (inputs, options) = parse_args(vec![
        source.into_os_string(),
        "-I".into(),
        first.into_os_string(),
        {
            let mut arg = OsString::from("-I");
            arg.push(second);
            arg
        },
        "-o".into(),
        output.clone().into_os_string(),
    ])
    .unwrap();
    drive(&inputs, &options).unwrap();
    assert!(Command::new(output).status().unwrap().success());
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
        ..Options::default()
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
        ..Options::default()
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
        ..Options::default()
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
        ..Options::default()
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
        ..Options::default()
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
            DriveError::MissingIncludeDirectory,
            "-I requires a directory",
            false,
        ),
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
        ..Options::default()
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
        ..Options::default()
    };
    let err = drive_with_options(&[input], &options, &tools).unwrap_err();
    assert!(matches!(err, DriveError::Publish { .. }), "got: {err}");
    assert_eq!(fs::read_to_string(&executable).unwrap(), "rival");
    assert!(staging_leftovers(tmp.path()).is_empty());
}

#[test]
fn drive_reports_staging_cleanup_failure_after_publishing() {
    if common::rerun_unprivileged("drive_reports_staging_cleanup_failure_after_publishing") {
        return;
    }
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
        ..Options::default()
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
