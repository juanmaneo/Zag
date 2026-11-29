//! Thin binary wrapper; all logic lives in the library so it can be tested.
//! Excluded from coverage via `cargo xtask coverage`.

fn main() {
    println!("{}", zag_driver::banner());
}
