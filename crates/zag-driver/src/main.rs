//! Thin command-line wrapper; all driver logic lives in the library.

use std::process::exit;

fn main() {
    let result = zag_driver::parse_args(std::env::args_os().skip(1).collect())
        .and_then(|(inputs, options)| zag_driver::drive(&inputs, &options));
    match result {
        Ok(result) => println!("linked {}", result.executable.display()),
        Err(err) => {
            eprintln!("zag-driver: {err}");
            exit(1);
        }
    }
}
