//! Thin command-line wrapper; all driver logic lives in the library.

use std::path::PathBuf;
use std::process::exit;

fn main() {
    let inputs: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    match zag_driver::drive(&inputs) {
        Ok(result) => println!("linked {}", result.executable.display()),
        Err(err) => {
            eprintln!("zag-driver: {err}");
            exit(1);
        }
    }
}
