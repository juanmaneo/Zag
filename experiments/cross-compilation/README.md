# Experiment: cross-compilation

## Goal

Make cross-compilation usable with minimal manual setup by treating the target
linker, C runtime, and sysroot as one coherent toolchain. Zig is a useful
reference because `zig cc` can provide target-aware compiler and linker support;
this is not a claim that rustc itself needs to be replaced.

## Status

- [x] Verify a Zig C cross-link probe for AArch64 Linux musl
- [x] Cross-compile a Rust `std` program and run it under QEMU
- [ ] Compare Zig's sysroot/linker behavior with `cargo-zigbuild`
- [x] Record reproducible setup, target coverage, and observed failure mode
- [ ] Determine whether rustc needs target metadata changes or Cargo/toolchain packaging only

## Verified probes

The following was verified on the development host:

- Zig `0.17.1` compiled `probe.c` for `aarch64-linux-musl`.
- Rust `1.102.0-nightly (c82ce1563 2026-11-27)` compiled the Rust `std` probe
  for `aarch64-unknown-linux-musl`, using Zig as its linker.
- The Rust output was a statically linked AArch64 ELF and ran successfully
  under `/usr/bin/qemu-aarch64`.

This demonstrates one working cross-link path when the matching Rust target
standard library, Zig, and QEMU are installed. It does **not** demonstrate a
bundled or relocatable sysroot, Cargo workflow, broad target coverage, or
`cargo-zigbuild` behavior. `cargo-zigbuild` has not been installed or tested.

### Zig C probe

From the repository root:

```sh
zig cc -target aarch64-linux-musl \
  experiments/cross-compilation/probe.c -o /tmp/zag-c-cross-probe
file /tmp/zag-c-cross-probe
readelf -h /tmp/zag-c-cross-probe
```

### Rust `std` probe

The installed Rust targets included `aarch64-unknown-linux-musl` and
`x86_64-unknown-linux-gnu`. From the repository root:

```sh
rustc --target aarch64-unknown-linux-musl \
  -C link-self-contained=no \
  -C linker=experiments/cross-compilation/zig-aarch64-linux-musl-linker.sh \
  experiments/cross-compilation/probe.rs \
  -o /tmp/zag-rust-cross-probe
file /tmp/zag-rust-cross-probe
readelf -l /tmp/zag-rust-cross-probe
/usr/bin/qemu-aarch64 /tmp/zag-rust-cross-probe
```

The program prints `zag cross-compilation probe`. The linker wrapper invokes
`zig cc -target aarch64-linux-musl` with rustc's linker arguments.

### Failure mode and workaround

The first Rust link attempt without `-C link-self-contained=no` failed because
Rust's self-contained musl startup objects and Zig's musl sysroot both supplied
startup entry points (`_start` and `_start_c`). Disabling Rust's self-contained
link inputs let Zig provide the target CRT and libc, and the resulting binary
linked and ran under QEMU. This is a verified workaround for this setup, not a
recommendation to disable self-contained linking for other targets.

## Next probes

Install and test `cargo-zigbuild` against the same target, and compare its
configuration and sysroot behavior with the direct rustc invocation above.
Then add coverage for additional targets and determine which components need to
come from rustup, Zig, Cargo, or the host OS before proposing a rustc feature.

## Open questions

- Which parts should be supplied by rustup, Zig, Cargo, or the host OS?
- Can one toolchain provide a sufficiently compatible libc and sysroot across
  target triples and libc variants?
- How should this experiment interact with mold and the Relibc experiment?
- Is the main upstream change in rustc target specifications, or is this better
  solved entirely in external tooling?
