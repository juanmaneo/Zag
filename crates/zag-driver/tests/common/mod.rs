use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

// The writer is a separate process so concurrent forks cannot inherit a writable
// descriptor for a script that another test is about to execute.
pub fn write_script(path: &Path, contents: &str) {
    let mut child = Command::new("sh")
        .args(["-c", "cat > \"$1\"", "sh"])
        .arg(path)
        .stdin(Stdio::piped())
        .spawn()
        .expect("script writer should start");
    let mut input = child.stdin.take().expect("script writer should have stdin");
    input
        .write_all(contents.as_bytes())
        .expect("script should be written");
    drop(input);
    assert!(
        child.wait().expect("script writer should finish").success(),
        "script writer should succeed"
    );
}

const UNPRIVILEGED_MARKER: &str = "ZAG_DRIVER_TEST_UNPRIVILEGED";
const NOBODY: &str = "65534";

/// Permission-based tests cannot fail as root, so they re-run themselves as
/// `nobody` via `setpriv`. Returns `true` when the caller should return early
/// because the re-run already executed the test; `false` when running as a
/// normal user (or inside the re-run).
pub fn rerun_unprivileged(test_name: &str) -> bool {
    let uid = Command::new("id").arg("-u").output().unwrap().stdout;
    if String::from_utf8_lossy(&uid).trim() != "0"
        || std::env::var_os(UNPRIVILEGED_MARKER).is_some()
    {
        return false;
    }
    let status = Command::new("setpriv")
        .args([
            &format!("--reuid={NOBODY}"),
            &format!("--regid={NOBODY}"),
            "--clear-groups",
        ])
        .arg(std::env::current_exe().unwrap())
        .args([test_name, "--exact", "--test-threads=1"])
        .env(UNPRIVILEGED_MARKER, "1")
        .status()
        .unwrap();
    assert!(
        status.success(),
        "unprivileged re-run of {test_name} failed"
    );
    true
}
