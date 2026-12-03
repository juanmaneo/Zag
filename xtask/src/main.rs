//! Thin entry point; all logic lives in `lib.rs`.

use std::process::exit;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(err) = xtask::run(&args) {
        eprintln!("error: {err}");
        exit(1);
    }
}
