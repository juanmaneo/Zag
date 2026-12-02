# Experiment: cross-compilation

## Goal

Make cross-compilation usable with minimal manual setup by treating the target
linker, C runtime, and sysroot as one coherent toolchain. Zig is a useful
reference because `zig cc` can provide target-aware compiler and linker support;
this is not a claim that rustc itself needs to be replaced.

## Status

- [x] Verify a native-host Zig cross-link probe for AArch64 Linux musl
- [ ] Cross-compile and run a Rust `no_std` or C-linked probe
- [ ] Cross-compile a Rust `std` program with an available target standard library
- [ ] Compare Zig's sysroot/linker behavior with `cargo-zigbuild`
- [ ] Record reproducible setup, target coverage, and failure modes
- [ ] Determine whether rustc needs target metadata changes or Cargo/toolchain packaging only

## Verified probe

On the development host, Zig 0.17.1 successfully compiled a C probe with
`zig cc -target aarch64-linux-musl`; `file` and `readelf` confirmed an AArch64
ELF executable. This verifies Zig's C cross-link path only. It does **not**
verify Rust cross-compilation, Rust `std`, or a relocatable/bundled sysroot
workflow.

At the time of this check, only `x86_64-unknown-linux-gnu` was installed as a
Rust target, and `cargo-zigbuild` was not installed. Rust cross-linking remains
pending rather than being inferred from the C probe.

## Reproduction and next probes

```sh
zig cc -target aarch64-linux-musl probe.c -o probe-aarch64
file probe-aarch64
readelf -h probe-aarch64
```

Next, install the relevant Rust target and try both a Rust `no_std` executable
and a `std` executable using the same target linker. Record all required
components (target libraries, linker, headers, libc, and sysroot), whether the
output runs under emulation or on target hardware, and the exact Cargo/rustc
configuration. Compare this with `cargo-zigbuild` before proposing a new rustc
feature.

## Open questions

- Which parts should be supplied by rustup, Zig, Cargo, or the host OS?
- Can one toolchain provide a sufficiently compatible libc and sysroot across
  target triples and libc variants?
- How should this experiment interact with mold and the Relibc experiment?
- Is the main upstream change in rustc target specifications, or is this better
  solved entirely in external tooling?
