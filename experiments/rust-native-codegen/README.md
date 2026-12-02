# Experiment: Rust-native codegen

## Goal

Evaluate `rustc_codegen_cranelift` as a Rust-written alternative codegen
backend for rustc. The question is whether a backend implemented in Rust can
provide a useful development/build option without implying that LLVM, C/C++
or the platform linker disappears from the rest of the toolchain.

## Status

- [x] Inspect current `rustc_codegen_cranelift` support and build instructions
- [x] Pin an upstream revision and its required nightly
- [x] Build the backend and run its configured test suite without changing Zag's default backend
- [ ] Compare compile time, runtime behavior, binary size, and feature coverage
- [ ] Measure unsupported language features, targets, and optimization gaps
- [ ] Decide whether any rustc-side patch is warranted

This is an evaluation of the existing backend, not an integration into Zag or a
change to rustc's default backend.

## Verified upstream snapshot

- Upstream: <https://github.com/rust-lang/rustc_codegen_cranelift>
- Revision: `a423469d10d0d2e8aed7f84d1a8a33fa518754f8` (2026-12-01)
- Required toolchain: `nightly-2026-11-30`, recorded in this experiment's
  `rust-toolchain.toml` to match the upstream checkout's pin.
- Build host/target: `x86_64-unknown-linux-gnu`
- Result: `./y.sh build` succeeded, including the optimized backend and its
  Cranelift-built sysroot. `./y.sh prepare` succeeded, and `./test.sh` exited
  successfully.
- The test run skipped `stdarch-core` and `stdarch-intrinsics` as unsupported
  for the selected setup. This is not a claim that every target or language
  feature is supported.

Zag's root toolchain resolved to Rust `1.102.0-nightly`
(`c82ce1563`, 2026-11-27), while this upstream snapshot pins the 2026-11-30
nightly. The recorded build and tests therefore verify the upstream-pinned
nightly, not the older root nightly.

Upstream's current README notes that `std::simd` works while `std::arch` is
partially supported, and panic unwinding remains experimental/unsupported on
some platforms; panic-abort is enabled by default. These are upstream-reported
limitations, not a complete feature-coverage audit by Zag.

## Reproduction

Clone the backend **outside the Zag workspace** so Cargo does not discover Zag's
root workspace while building the backend's helper crates:

```sh
git clone --filter=blob:none --no-checkout \
  https://github.com/rust-lang/rustc_codegen_cranelift.git
cd rustc_codegen_cranelift
git fetch --depth=1 origin a423469d10d0d2e8aed7f84d1a8a33fa518754f8
git checkout --detach FETCH_HEAD
./y.sh build
./y.sh prepare
./test.sh
```

When first built inside Zag's ignored `target/` directory, Cargo inherited the
parent workspace. The temporary test checkout needed local empty `[workspace]`
markers to isolate its manifests; those markers are not part of the upstream
revision and should not be needed for a standalone clone.

## Results still needed

No comparative benchmark has been run. Before drawing performance conclusions,
use the same Rust nightly, host, project revisions, and build settings for LLVM
and Cranelift; report clean and incremental compile time, runtime behavior, and
binary size separately. Expand target and feature coverage, documenting
failures and workarounds rather than treating them as noise.

## Proposed test matrix

Use the same compiler revision, host, and representative Rust projects for
both LLVM and Cranelift. Keep build time separate from execution time and binary
size. Start with:

- small debug and optimized Rust binaries;
- a library and a binary with a moderate dependency graph;
- tests exercising unwinding/panic behavior and common SIMD/atomic operations;
- supported host/target combinations, recording unsupported cases as such;
- clean and incremental builds, with warm-up and repeated measurements.

For each case, record whether it compiles, tests pass, runtime output is
correct, and any backend-specific workaround is required. Avoid performance
claims until the workload set and measurement process are documented.

## Constraints and next steps

1. Follow the upstream `rustc_codegen_cranelift` README for the checkout's
   supported build procedure; its nightly compatibility can change frequently.
2. Keep the Cranelift revision and rustc nightly pins aligned; bump them
   deliberately and re-run the build/tests before collecting new results.
3. Treat unsupported intrinsics, inline assembly, target features, and
   optimization differences as compatibility results, not noise.
4. Keep any rustc patch out of scope until a concrete missing interface is
   demonstrated. This experiment is initially an evaluation of an existing
   backend, not a proposal to replace LLVM wholesale.
