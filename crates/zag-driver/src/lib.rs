//! Out-of-tree rustc driver for Zag experiments.
//!
//! This crate will use `#![feature(rustc_private)]` to access rustc internals,
//! similar to Clippy and Miri. Logic lives in the library so it can be
//! unit-tested; `main.rs` is a thin wrapper excluded from coverage.
#![feature(rustc_private)]

/// Banner printed by the driver binary.
pub fn banner() -> String {
    "zag-driver: rustc_private driver placeholder".into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn banner_mentions_driver() {
        assert!(banner().contains("zag-driver"));
    }
}
