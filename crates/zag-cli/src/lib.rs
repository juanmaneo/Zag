//! Zag CLI logic.
//!
//! Everything lives in the library so it can be unit-tested; `main.rs` is a
//! thin wrapper excluded from coverage. Test coverage is enforced at
//! 100% (files, lines, regions, functions) by `cargo xtask coverage`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Injected repository context; built from [`find_repo_root`] in `main`.
pub struct Ctx {
    pub root: PathBuf,
}

pub fn run(ctx: &Ctx, args: &[String]) -> Result<(), String> {
    match args.first().map(String::as_str) {
        Some("sync") => sync(ctx),
        Some("new") => new(ctx, args.get(1).ok_or("usage: zag new <idea>")?),
        Some("build") => build(ctx),
        Some("test") => test(ctx, args.get(1).ok_or("usage: zag test <rustc-test-path>")?),
        Some("pr") => {
            Err("zag pr: not implemented yet (planned: bless, squash, PR description)".into())
        }
        Some(cmd) => Err(format!(
            "unknown command `{cmd}` (known: sync, new, build, test, pr)"
        )),
        None => {
            print_usage();
            Ok(())
        }
    }
}

pub fn print_usage() {
    println!(
        "zag — workflow tool for Rust compiler contributors\n\n\
         usage: zag <command>\n\n\
         commands:\n  \
         sync   update vendor/rust to upstream and rebase experiment branches\n  \
         new    create an experiment dir, driver skeleton and submodule branch\n  \
         build  run bootstrap with the tuned config (./x build library)\n  \
         test   run an x.py test path, tidy, and fmt --check\n  \
         pr     bless tests, squash, generate PR description (not yet implemented)"
    );
}

/// Walk up from `start` to find the repo root (the dir containing `vendor/rust`).
pub fn find_repo_root(start: &Path) -> Result<PathBuf, String> {
    for dir in start.ancestors() {
        if dir.join("vendor/rust").is_dir() {
            return Ok(dir.to_path_buf());
        }
    }
    Err("not inside a zag repo (no vendor/rust found in any parent directory)".into())
}

/// Run `git -C <dir> <args>`.
///
/// `program` is injectable so tests can cover the spawn-failure path without
/// touching the environment.
fn run_git(dir: &Path, program: &str, args: &[&str]) -> Result<(), String> {
    let status = Command::new(program)
        .arg("-C")
        .arg(dir)
        .args(args)
        .status()
        .map_err(|e| format!("failed to run {program}: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("git {args:?} failed in {}", dir.display()))
    }
}

/// `zag sync`: update the submodule to upstream and rebase experiment branches.
fn sync(ctx: &Ctx) -> Result<(), String> {
    println!("==> updating vendor/rust to upstream main");
    run_git(
        &ctx.root,
        "git",
        &[
            "submodule",
            "update",
            "--remote",
            "--depth",
            "1",
            "vendor/rust",
        ],
    )?;

    // Rebase each experiment branch (zag/<idea>) onto the new submodule HEAD.
    if let Ok(entries) = fs::read_dir(ctx.root.join("experiments")) {
        for entry in entries.flatten() {
            let idea = entry.file_name().to_string_lossy().into_owned();
            let branch = format!("zag/{idea}");
            println!("==> rebasing branch {branch} in vendor/rust");
            if let Err(err) = run_git(
                &ctx.root.join("vendor/rust"),
                "git",
                &["rebase", "HEAD", &branch],
            ) {
                println!(
                    "    note: {err}; fix manually with `git -C vendor/rust rebase --abort` if needed"
                );
            }
        }
    }
    Ok(())
}

/// `zag new <idea>`: create an experiment dir, driver skeleton and submodule branch.
fn new(ctx: &Ctx, idea: &str) -> Result<(), String> {
    if idea.contains('/') || idea.contains('\\') || idea.contains("..") {
        return Err("idea name must be a simple identifier (no slashes or '..')".into());
    }
    let dir = ctx.root.join("experiments").join(idea);
    // An experiment counts as existing once its README is in place; an empty
    // leftover dir is completed rather than rejected.
    if dir.join("README.md").exists() {
        return Err(format!(
            "experiment `{idea}` already exists at {}",
            dir.display()
        ));
    }
    fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
    for (name, contents) in [
        ("README.md", readme_template(idea)),
        ("rust-toolchain.toml", toolchain_template()),
    ] {
        fs::write(dir.join(name), contents)
            .map_err(|e| format!("cannot write {}/{}: {e}", dir.display(), name))?;
    }

    // Create a branch in the submodule for rustc-side patches.
    let branch = format!("zag/{idea}");
    run_git(
        &ctx.root.join("vendor/rust"),
        "git",
        &["checkout", "-b", &branch],
    )?;

    println!("created experiment `{idea}`:");
    println!("  {}/README.md", dir.display());
    println!("  {}/rust-toolchain.toml", dir.display());
    println!("  branch `{branch}` created in vendor/rust");
    Ok(())
}

fn readme_template(idea: &str) -> String {
    format!(
        "# Experiment: {idea}\n\n\
         Goal: (describe the hypothesis and what upstream change it feeds).\n\n\
         ## Status\n\n\
         - [ ] Prototype out-of-tree (driver / formality / Miri)\n\
         - [ ] Patch series against vendor/rust\n\
         - [ ] Upstream PR (MCP first if policy-level)\n\n\
         ## Notes\n\n\
         Record findings here. Patches land as format-patch series in `patches/{idea}/`.\n"
    )
}

fn toolchain_template() -> String {
    "# Pin the nightly used by this experiment.\n\
     # rustc_private drivers break on nightly bumps; bump this deliberately and\n\
     # re-verify the driver builds (README.md section 4).\n\
     [toolchain]\n\
     channel = \"nightly\"\n\
     components = [\"rustc-dev\", \"llvm-tools\"]\n"
        .into()
}

/// `zag build`: run bootstrap with the tuned config.
fn build(ctx: &Ctx) -> Result<(), String> {
    let rust_dir = ctx.root.join("vendor/rust");
    println!("==> running x.py build library in vendor/rust (long first build)");
    if let Err(error) = run_xpy(&rust_dir, &["build", "library"]) {
        return if error.starts_with("failed to run") {
            Err(error)
        } else {
            Err("bootstrap failed".into())
        };
    }
    println!("bootstrap finished");
    Ok(())
}

/// `zag test <rustc-test-path>`: run a focused test path and rustc's checks.
fn test(ctx: &Ctx, suite: &str) -> Result<(), String> {
    let rust_dir = ctx.root.join("vendor/rust");
    validate_test_path(&rust_dir, suite)?;
    println!("==> running rustc tests for {suite}");
    run_xpy(&rust_dir, &["test", suite])?;
    println!("==> running rustc tidy");
    run_xpy(&rust_dir, &["test", "tidy"])?;
    println!("==> checking rustc formatting");
    run_xpy(&rust_dir, &["fmt", "--check"])?;
    Ok(())
}

fn validate_test_path(rust_dir: &Path, suite: &str) -> Result<(), String> {
    let relative = Path::new(suite);
    if suite.is_empty()
        || suite.contains('\\')
        || relative.is_absolute()
        || relative
            .components()
            .any(|component| !matches!(component, std::path::Component::Normal(_)))
        || relative
            .components()
            .next()
            .and_then(|component| component.as_os_str().to_str())
            .is_some_and(|component| component.starts_with('-'))
    {
        return Err("rustc test path must be a safe relative path under vendor/rust".into());
    }

    let root = rust_dir
        .canonicalize()
        .map_err(|e| format!("cannot resolve {}: {e}", rust_dir.display()))?;
    let path = rust_dir
        .join(relative)
        .canonicalize()
        .map_err(|e| format!("rustc test path does not exist: {suite}: {e}"))?;
    if !path.starts_with(&root) {
        return Err("rustc test path must stay under vendor/rust".into());
    }
    Ok(())
}

fn run_xpy(rust_dir: &Path, args: &[&str]) -> Result<(), String> {
    // Newer checkouts have `./x`; fall back to `./x.py`.
    let x = if rust_dir.join("x").exists() {
        "./x"
    } else {
        "./x.py"
    };
    let status = Command::new(x)
        .args(args)
        .current_dir(rust_dir)
        .status()
        .map_err(|e| format!("failed to run {x}: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("{x} {args:?} failed"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static TMP_COUNTER: AtomicUsize = AtomicUsize::new(0);

    /// Unique temp dir, cleaned up on drop.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(tag: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "zag-cli-test-{}-{}-{}",
                tag,
                std::process::id(),
                TMP_COUNTER.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir_all(&path).unwrap();
            TempDir(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            // Undo any read-only perms so removal succeeds.
            let _ = fs::set_permissions(&self.0, fs::Permissions::from_mode(0o755));
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// Run git with isolated config so the developer's global config can't
    /// interfere with tests.
    fn git(dir: &Path, args: &[&str]) -> std::process::Output {
        Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .expect("git must be installed for tests")
    }

    fn git_ok(dir: &Path, args: &[&str]) {
        let out = git(dir, args);
        assert!(
            out.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    /// Parent repo with a real local submodule at `vendor/rust` plus an
    /// `experiments/linker-mold` dir. Returns (parent, child); the child must
    /// stay alive while the submodule is in use.
    fn temp_repo(tag: &str) -> (TempDir, TempDir) {
        let child = TempDir::new(&format!("{tag}-child"));
        git_ok(child.path(), &["init", "-q", "--initial-branch=main"]);
        git_ok(
            child.path(),
            &[
                "-c",
                "user.name=zag",
                "-c",
                "user.email=zag@example.com",
                "commit",
                "-q",
                "--allow-empty",
                "-m",
                "init",
            ],
        );

        let parent = TempDir::new(&format!("{tag}-parent"));
        git_ok(parent.path(), &["init", "-q", "--initial-branch=main"]);
        let url = child.path().to_string_lossy().into_owned();
        // protocol.file.allow=always: git >= 2.38.1 blocks file-transport
        // submodule clones by default; our URLs are local test paths.
        git_ok(
            parent.path(),
            &[
                "-c",
                "protocol.file.allow=always",
                "submodule",
                "add",
                "-q",
                &url,
                "vendor/rust",
            ],
        );
        // The fetch inside `submodule update --remote` also needs file
        // transport allowed; repo-local config keeps production code unchanged.
        git_ok(
            &parent.path().join("vendor/rust"),
            &["config", "protocol.file.allow", "always"],
        );
        fs::create_dir_all(parent.path().join("experiments/linker-mold")).unwrap();
        (parent, child)
    }

    fn ctx_of(dir: &TempDir) -> Ctx {
        Ctx {
            root: dir.path().to_path_buf(),
        }
    }

    fn write_executable(path: &Path, script: &str) {
        // Unlink first: rewriting a file a child just executed can hit
        // ETXTBSY ("Text file busy"); unlink is not blocked.
        let _ = fs::remove_file(path);
        fs::write(path, script).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[test]
    fn find_repo_root_ok_and_err() {
        let tmp = TempDir::new("root");
        fs::create_dir_all(tmp.path().join("a/vendor/rust")).unwrap();
        assert_eq!(
            find_repo_root(&tmp.path().join("a/deep")).unwrap(),
            tmp.path().join("a")
        );
        assert!(find_repo_root(tmp.path()).is_err());
    }

    #[test]
    fn usage_unknown_and_stubs() {
        let tmp = TempDir::new("run-stubs");
        let ctx = ctx_of(&tmp);
        run(&ctx, &[]).unwrap();
        assert!(
            run(&ctx, &["nope".to_string()])
                .unwrap_err()
                .contains("unknown command")
        );
        assert!(
            run(&ctx, &["test".to_string()])
                .unwrap_err()
                .contains("usage: zag test")
        );
        assert!(run(&ctx, &["pr".to_string()]).is_err());
        assert!(
            run(&ctx, &["new".to_string()])
                .unwrap_err()
                .contains("usage: zag new")
        );
    }

    #[test]
    fn test_runs_suite_tidy_and_format_checks() {
        let (parent, _child) = temp_repo("test-success");
        let rust_dir = parent.path().join("vendor/rust");
        fs::create_dir_all(rust_dir.join("tests/ui/linking")).unwrap();
        let log = parent.path().join("x-log");
        let script = format!(
            r#"#!/bin/sh
printf '%s\n' "$*" >> '{}'
exit 0
"#,
            log.display()
        );
        write_executable(&rust_dir.join("x"), &script);

        run(
            &ctx_of(&parent),
            &["test".to_string(), "tests/ui/linking".to_string()],
        )
        .unwrap();
        assert_eq!(
            fs::read_to_string(log).unwrap(),
            "test tests/ui/linking\ntest tidy\nfmt --check\n"
        );
    }

    #[test]
    fn test_failures_stop_pipeline_and_spawn_errors_are_reported() {
        let (parent, _child) = temp_repo("test-errors");
        let rust_dir = parent.path().join("vendor/rust");
        fs::create_dir_all(rust_dir.join("tests/ui/linking")).unwrap();
        let ctx = ctx_of(&parent);
        let x = rust_dir.join("x");

        let err = run(&ctx, &["test".to_string(), "tests/ui/linking".to_string()]).unwrap_err();
        assert!(err.contains("failed to run ./x.py"));

        write_executable(
            &x,
            r#"#!/bin/sh
exit 1
"#,
        );
        let err = run(&ctx, &["test".to_string(), "tests/ui/linking".to_string()]).unwrap_err();
        assert!(err.contains("tests/ui/linking") && err.contains("failed"));

        write_executable(
            &x,
            r#"#!/bin/sh
if [ "$1" = test ] && [ "$2" = tidy ]; then exit 1; fi
exit 0
"#,
        );
        let err = run(&ctx, &["test".to_string(), "tests/ui/linking".to_string()]).unwrap_err();
        assert!(err.contains("tidy") && err.contains("failed"));

        write_executable(
            &x,
            r#"#!/bin/sh
if [ "$1" = fmt ]; then exit 1; fi
exit 0
"#,
        );
        let err = run(&ctx, &["test".to_string(), "tests/ui/linking".to_string()]).unwrap_err();
        assert!(err.contains("fmt") && err.contains("failed"));
    }

    #[test]
    fn test_validates_paths_and_xpy_fallback() {
        use std::os::unix::fs::symlink;

        let (parent, _child) = temp_repo("test-paths");
        let rust_dir = parent.path().join("vendor/rust");
        let suite = rust_dir.join("tests/ui/linking");
        fs::create_dir_all(&suite).unwrap();
        for bad in ["", "../outside", "/tmp", "-v", r"tests\ui"] {
            assert!(
                validate_test_path(&rust_dir, bad).is_err(),
                "accepted unsafe path {bad:?}"
            );
        }
        assert!(validate_test_path(&rust_dir, "tests/missing").is_err());
        let outside = parent.path().join("outside");
        fs::create_dir_all(&outside).unwrap();
        symlink(&outside, rust_dir.join("tests/escape")).unwrap();
        assert!(validate_test_path(&rust_dir, "tests/escape").is_err());
        assert!(test(&ctx_of(&parent), "tests/escape").is_err());

        let missing_root = parent.path().join("missing-rust");
        assert!(validate_test_path(&missing_root, "tests/ui").is_err());

        let log = parent.path().join("xpy-log");
        let script = format!(
            r#"#!/bin/sh
printf '%s\n' "$*" >> '{}'
exit 0
"#,
            log.display()
        );
        write_executable(&rust_dir.join("x.py"), &script);
        fs::create_dir_all(rust_dir.join("tests/ui")).unwrap();
        run(
            &ctx_of(&parent),
            &["test".to_string(), "tests/ui".to_string()],
        )
        .unwrap();
        assert_eq!(
            fs::read_to_string(log).unwrap(),
            "test tests/ui\ntest tidy\nfmt --check\n"
        );
    }

    #[test]
    fn new_rejects_bad_names() {
        let tmp = TempDir::new("new-bad");
        let ctx = ctx_of(&tmp);
        for bad in ["a/b", "a\\b", "..a"] {
            assert!(
                run(&ctx, &["new".to_string(), bad.to_string()]).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn new_success_then_already_exists() {
        let (parent, _child) = temp_repo("new-ok");
        let ctx = ctx_of(&parent);
        run(&ctx, &["new".to_string(), "linker-mold".to_string()]).unwrap();
        assert!(
            parent
                .path()
                .join("experiments/linker-mold/README.md")
                .exists()
        );
        assert!(
            parent
                .path()
                .join("experiments/linker-mold/rust-toolchain.toml")
                .exists()
        );
        let err = run(&ctx, &["new".to_string(), "linker-mold".to_string()]).unwrap_err();
        assert!(err.contains("already exists"));
    }

    #[test]
    fn new_create_dir_error_when_experiments_readonly() {
        let (parent, _child) = temp_repo("new-ro-parent");
        let experiments = parent.path().join("experiments");
        fs::set_permissions(&experiments, fs::Permissions::from_mode(0o555)).unwrap();
        let err = run(&ctx_of(&parent), &["new".to_string(), "x".to_string()]).unwrap_err();
        assert!(err.contains("cannot create"));
        fs::set_permissions(&experiments, fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[test]
    fn new_write_error_when_dir_readonly() {
        let (parent, _child) = temp_repo("new-ro-dir");
        let dir = parent.path().join("experiments/x");
        fs::create_dir_all(&dir).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o555)).unwrap();
        let err = run(&ctx_of(&parent), &["new".to_string(), "x".to_string()]).unwrap_err();
        assert!(err.contains("cannot write"));
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[test]
    fn new_git_error_when_branch_exists() {
        let (parent, _child) = temp_repo("new-branch");
        git_ok(&parent.path().join("vendor/rust"), &["branch", "zag/y"]);
        let err = run(&ctx_of(&parent), &["new".to_string(), "y".to_string()]).unwrap_err();
        assert!(err.contains("git") && err.contains("failed"));
    }

    #[test]
    fn sync_fails_without_submodule() {
        let tmp = TempDir::new("sync-broken");
        fs::create_dir_all(tmp.path().join("vendor/rust")).unwrap();
        assert!(run(&ctx_of(&tmp), &["sync".to_string()]).is_err());
    }

    #[test]
    fn sync_rebases_existing_and_notes_missing_branches() {
        let (parent, _child) = temp_repo("sync");
        run(
            &ctx_of(&parent),
            &["new".to_string(), "linker-mold".to_string()],
        )
        .unwrap();
        fs::create_dir_all(parent.path().join("experiments/no-branch")).unwrap();
        run(&ctx_of(&parent), &["sync".to_string()]).unwrap();
    }

    #[test]
    fn sync_ok_without_experiments_dir() {
        let (parent, _child) = temp_repo("sync-noexp");
        fs::remove_dir_all(parent.path().join("experiments")).unwrap();
        run(&ctx_of(&parent), &["sync".to_string()]).unwrap();
    }

    #[test]
    fn build_spawn_error_failure_success_and_xpy_fallback() {
        let (parent, _child) = temp_repo("build");
        let ctx = ctx_of(&parent);
        // Neither ./x nor ./x.py exists -> spawn error.
        assert!(
            run(&ctx, &["build".to_string()])
                .unwrap_err()
                .contains("failed to run ./x")
        );
        // ./x exits non-zero.
        write_executable(&parent.path().join("vendor/rust/x"), "#!/bin/sh\nexit 1\n");
        assert!(
            run(&ctx, &["build".to_string()])
                .unwrap_err()
                .contains("bootstrap failed")
        );
        // ./x succeeds.
        write_executable(&parent.path().join("vendor/rust/x"), "#!/bin/sh\nexit 0\n");
        run(&ctx, &["build".to_string()]).unwrap();
        // ./x.py fallback once ./x is gone.
        fs::remove_file(parent.path().join("vendor/rust/x")).unwrap();
        write_executable(
            &parent.path().join("vendor/rust/x.py"),
            "#!/bin/sh\nexit 0\n",
        );
        run(&ctx, &["build".to_string()]).unwrap();
    }

    #[test]
    fn run_dispatches_sync_and_build() {
        let (parent, _child) = temp_repo("dispatch");
        write_executable(&parent.path().join("vendor/rust/x"), "#!/bin/sh\nexit 0\n");
        let ctx = ctx_of(&parent);
        run(&ctx, &["build".to_string()]).unwrap();
        run(&ctx, &["sync".to_string()]).unwrap();
    }

    #[test]
    fn run_git_covers_spawn_and_failure() {
        let tmp = TempDir::new("git");
        // Bogus program -> spawn error.
        assert!(
            run_git(tmp.path(), "definitely-not-git-zag", &["status"])
                .unwrap_err()
                .contains("failed to run")
        );
        // Real git, failing command (not a repo).
        assert!(run_git(tmp.path(), "git", &["status"]).is_err());
        // Real git, succeeding command.
        git_ok(tmp.path(), &["init", "-q", "--initial-branch=main"]);
        assert!(run_git(tmp.path(), "git", &["status"]).is_ok());
    }

    #[test]
    fn templates_mention_idea_and_nightly() {
        assert!(readme_template("my-idea").contains("my-idea"));
        assert!(toolchain_template().contains("nightly"));
    }
}
