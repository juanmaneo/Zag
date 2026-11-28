use std::env;

/// Simple Zag CLI implementation.
fn main() {
    let args: Vec<String> = env::args().collect();
    println!("zag CLI");
    println!("Arguments: {:?}", args);
}
