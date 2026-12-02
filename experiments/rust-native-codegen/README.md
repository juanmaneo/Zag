# Experiment: Rust-native codegen

## Goal

Evaluate `rustc_codegen_cranelift` as a Rust-written alternative codegen
backend for rustc. The question is whether a backend implemented in Rust can
provide a useful development/build option without implying that LLVM, C/C++
or the platform linker disappears from the rest of the toolchain.

## Status

- [ ] Inspect current `rustc_codegen_cranelift` support and build instructions
- [ ] Pin an upstream revision compatible with the selected rustc nightly
- [ ] Build and run its test suite without changing Zag's default backend
- [ ] Compare compile time, runtime behavior, binary size, and feature coverage
- [ ] Record unsupported language features, targets, and optimization gaps
- [ ] Decide whether any rustc-side patch is warranted

No Cranelift build or benchmark has been run as part of this experiment yet.
The repository is a plan/scaffold, not a backend integration.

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
2. Pin both the Cranelift revision and rustc nightly in this experiment before
   collecting results.
3. Treat unsupported intrinsics, inline assembly, target features, and
   optimization differences as compatibility results, not noise.
4. Keep any rustc patch out of scope until a concrete missing interface is
   demonstrated. This experiment is initially an evaluation of an existing
   backend, not a proposal to replace LLVM wholesale.
