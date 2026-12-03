#[test]
fn generated_metadata_matches_running_target() {
    let info = include_str!(concat!(env!("OUT_DIR"), "/info.txt"));
    assert!(
        info.contains("target=aarch64-unknown-linux-musl target_arch=aarch64"),
        "unexpected Cargo target metadata: {info}"
    );
    assert_eq!(
        std::env::consts::ARCH,
        "aarch64",
        "test must run on the target"
    );
}
