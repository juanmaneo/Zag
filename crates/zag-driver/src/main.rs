#![feature(rustc_private)]

/// Out-of-tree rustc driver for Zag experiments.
//!
/// This crate uses `#![feature(rustc_private)]` to access rustc internals,
//! similar to Clippy and Miri.

fn main() {
    println!("zag-driver: rustc_private driver placeholder");
}
