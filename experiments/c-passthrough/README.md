# Experiment: C passthrough

## Goal

Accept C translation units alongside Rust source in the Zag driver, similar to
`zig cc`, and determine the smallest useful compiler-driver interface that
could inform an upstream rustc proposal.

## Status

- [x] Initial `.c` / `.rs` file-argument prototype in `crates/zag-driver`
- [x] Compile C with Clang and Rust source to object files, then link through Clang
- [x] Mixed C/Rust executable smoke test on the host
- [ ] Define command-line option and output naming behavior
- [ ] Integrate with Cargo and dependency/build-script handling
- [ ] Test diagnostics, archives, multiple translation units, target flags, and cross-linking
- [ ] Decide whether to shell out to Clang or use a library interface

## Current prototype

Run the driver with source paths, for example:

```sh
cargo run -p zag-driver -- path/to/main.c path/to/module.rs
```

C files are compiled with `clang -c`; Rust files are compiled by `rustc` as
object-producing libraries; Clang links the objects into an executable named
after the first input. A mixed program should provide `main` in C and expose
Rust functions using the C ABI.

This is deliberately not a complete `zig cc` implementation: there is no
argument parser, Cargo integration, include/library search model, archive
handling, target selection, or compatibility promise. Tool executables are
found on `PATH` in normal use. The source-level behavior is covered by injected
toolchain tests; the mixed executable smoke test was also run on the host.

## Next steps

1. Specify the accepted driver arguments and how compiler/linker flags are split.
2. Exercise useful C features and failures (headers, multiple objects, static
   libraries, diagnostics, and duplicate basenames).
3. Make target/sysroot selection compose with the cross-compilation experiment.
4. Compare the maintenance and distribution costs of shelling out to Clang with
   using `libclang`; do not assume the latter is preferable.
5. Revisit whether this belongs in rustc or in a companion driver once the
   prototype demonstrates a user-facing benefit.
