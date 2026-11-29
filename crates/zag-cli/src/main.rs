//! Thin binary wrapper; all logic lives in the library so it can be tested.
//! Excluded from coverage via `cargo xtask coverage`.

use std::process::exit;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = std::env::current_dir()
        .map_err(|e| format!("cannot read cwd: {e}"))
        .and_then(|cwd| zag_cli::find_repo_root(&cwd))
        .and_then(|root| zag_cli::run(&zag_cli::Ctx { root }, &args));
    if let Err(err) = result {
        eprintln!("error: {err}");
        exit(1);
    }
}
