//! Thin command-line wrapper; all driver logic lives in the library.

use std::process::exit;

fn main() {
    match zag_driver::run_cli(std::env::args_os().skip(1).collect()) {
        Ok(zag_driver::CliResult::Linked(executable)) => {
            println!("linked {}", executable.display());
        }
        Ok(zag_driver::CliResult::Linker) => {}
        Err(err) => {
            eprintln!("zag-driver: {err}");
            exit(1);
        }
    }
}
