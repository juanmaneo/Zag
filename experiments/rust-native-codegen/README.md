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
- [x] Compare compile time, runtime behavior, and binary size on the probe set below
- [ ] Compare feature coverage (language features, targets) across backends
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

Compile time, runtime, and binary size are measured for three probes (see
Results). The panic-unwinding probe below covers one feature on one target.
Broader compatibility remains unmeasured.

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

## Comparison: LLVM vs Cranelift

All numbers come from `probes/bench.sh` on one host, one toolchain, one set of
flags. Raw hyperfine JSON, `size.tsv`, `check.txt` and `env.txt` are written to
`work/results/` (git-ignored). Regenerate with the sections listed in
`probes/bench.sh`.

### Methodology

- Toolchain: `nightly-2026-11-30` (rustc `1.102.0-nightly (2be539647)`) for all
  rows. The Cranelift rows use the upstream `a423469d` build from
  `work/rustc_codegen_cranelift/dist` (Cranelift 0.138.0).
- Configurations:
  - `llvm`: stock `rustc` (LLVM codegen, LLVM-built sysroot).
  - `clif`: `dist/bin/rustc-clif` (Cranelift codegen, Cranelift-built sysroot;
    upstream default).
  - `clif-llvmstd`: `rustc -Zcodegen-backend=librustc_codegen_cranelift.so`
    (Cranelift codegen, LLVM-built sysroot). Isolates the codegen backend.
- Flags, identical across rows: `-Cpanic=abort`, `-Cdebuginfo=0`,
  `--edition 2024`. Single files use `-Copt-level=0` or `3`. Ripgrep uses cargo
  `--offline -p ripgrep`, with `CARGO_PROFILE_{RELEASE,DEV}_DEBUG=0` and
  `..._PANIC=abort` (the release profile in ripgrep sets `debug = 1`). Panic is
  forced to abort because upstream reports unwinding as experimental and
  panic-abort as the default. The `clif` wrapper also passes `-Cpanic=abort` to build scripts and proc-macros,
  while the LLVM rows apply it via the profile. This can slightly skew ripgrep
  build times, but not the runtime or binary size.
- Opt levels: Cranelift maps `opt-level=0` to its no-optimization mode and every
  other level to one `speed_and_size` mode. So only two levels are comparable.
  `O3` here means LLVM `-O3` against Cranelift's single optimized mode, not
  equal optimization effort.
- Compile time: hyperfine, `--prepare` removes the output (single files) or the
  per-config target dir (ripgrep clean builds). Single files: 10 runs, 2 warm-up.
  Ripgrep: 5 runs, 1 warm-up. Incremental (dev): one warm build, then each run
  edits one comment line in `crates/core/main.rs` of the snapshot and rebuilds.
  The edit is restored afterwards.
- Runtime: hyperfine. `generics_iter` at O0 (5 runs) and O3 (10 runs), with 1
  warm-up. Ripgrep release (10 runs, 2 warm-up) runs `probes/rg-workload.sh`:
  three `--sort path` counts over the pinned `library/` source tree (84 MB,
  3785 files). Output md5s match across all rows (`check`).
- Binary size: `stat` bytes and `size -B` sections.
- Ripgrep source: `git archive` of `experiments/linker-mold/bench/projects/ripgrep`
  at `3e85c6c1`, copied to `work/ripgrep` (not built in place, because that
  checkout has local edits). `rg --version` reports Zag's HEAD hash because
  ripgrep's `build.rs` reads the enclosing git repo; this is identical across rows.
- Host: AMD Ryzen 7 5800U (16 threads), governor `performance`, 62 GiB RAM. Other
  agents shared the machine: load average was about 4-5 before the ripgrep builds
  and about 8.6 during them. Timings are noisy; see the spread columns.

### Compile time (median seconds, n = runs)

| Program | Mode | llvm | clif | clif-llvmstd |
|---|---|---|---|---|
| hello | O0 | 0.071 (10) | 0.070 (10) | 0.068 (10) |
| hello | O3 | 0.074 (10) | 0.069 (10) | 0.068 (10) |
| generics_iter | O0 | 0.129 (10) | 0.148 (10) | 0.153 (10) |
| generics_iter | O3 | 0.311 (10) | 0.169 (10) | 0.167 (10) |
| ripgrep | release, clean | 12.98 (5) | 8.06 (5) | 7.86 (5) |
| ripgrep | dev, clean | 7.18 (5) | 6.90 (5) | 7.04 (5) |
| ripgrep | dev, incremental (1-line edit) | 0.551 (5) | 0.516 (5) | 0.504 (5) |

Ripgrep clean builds ran in the same window (load about 8.6 at the end); spread
is in the JSON. Ripgrep release LLVM spread was 12.1-13.3 s.

### Runtime (median seconds, n = runs)

| Workload | llvm | clif | clif-llvmstd |
|---|---|---|---|
| generics_iter O0 | 9.07 (5) | 10.82 (5) | 11.97 (5, min 10.50, max 13.34) |
| generics_iter O3 | 0.628 (10) | 6.76 (10) | 6.50 (10) |
| ripgrep release, 3 searches, -j1 | 0.687 (10) | 3.96 (10) | 4.40 (10, min 2.20, max 5.67) |

All three generics binaries print identical output at O0 and O3.

### Binary size (bytes, unstripped)

| Binary | llvm | clif | clif-llvmstd |
|---|---|---|---|
| hello, O0 | 4,531,624 | 5,833,208 | 4,532,344 |
| hello, O3 | 4,530,800 | 5,832,976 | 4,532,128 |
| generics_iter, O0 | 4,691,536 | 6,078,360 | 4,760,504 |
| generics_iter, O3 | 4,589,576 | 6,038,192 | 4,716,912 |
| ripgrep, release | 6,403,440 | 21,699,720 | 19,529,856 |
| ripgrep, dev | 13,000,672 | 21,745,304 | 19,576,800 |

Ripgrep release `.text`: 4.47 MB (llvm) vs 13.19 MB (clif). Not investigated
why Cranelift's text is this large.

### Interpretation (this probe set only)

- Cranelift compiled ripgrep clean in about 60% of LLVM's release time and about
  the same as LLVM dev time. Incremental dev builds were similar.
- Cranelift's optimized output ran ripgrep's workload about 6x slower than LLVM
  release, and generics_iter O3 about 10x slower. This is a rough measure of the
  optimization gap, not a general claim.
- Cranelift binaries are larger, mainly from `.text`.
- The LLVM-built sysroot (`clif-llvmstd`) changes little, so the gap is in codegen.

### Not measured

- Feature and target coverage beyond these probes, and the upstream test suite
  re-run on other revisions (the recorded run is `a423469d`).
- `--sysroot none`, LTO (`release-lto` in ripgrep), `codegen-units` variants,
  incremental release builds, stripped binary sizes, and other crates (tokei,
  bat).
- Other targets and hosts, and wall-clock time on an idle machine.
- The `unsafe fn` and `impl<[A-Z]` searches are not separately verified beyond
  the matching md5.
- Cranelift optimization levels beyond the two modes described above.

## Compatibility probe: panic unwinding

`probes/unwind/main.rs` calls `catch_unwind` on a function that panics and
checks the original `&str` payload. The script does not explicitly pass
`-Cpanic=abort`; the `clif` wrapper may supply its own flags. From `experiments/rust-native-codegen`, run `sh probes/unwind.sh` with the
pinned backend build available at `work/rustc_codegen_cranelift/dist` (copy
`dist/` there if built outside the workspace). Each run writes a fresh
`work/results/unwind-<UTC stamp>-<pid>.txt` (git-ignored) and a matching fresh
`work/out/unwind-<UTC stamp>-<pid>/` for per-config build and run logs. Existing
files are never overwritten.

Results (`nightly-2026-11-30`, x86_64-unknown-linux-gnu, `-Copt-level=0`, one run):

| Config | build exit | run exit | `caught unwind probe` |
|---|---|---|---|
| llvm | 0 | 0 | yes |
| clif (Cranelift sysroot) | 0 | 134 (abort) | no |
| clif-llvmstd (LLVM sysroot) | 0 | 101 | no |
| clif-llvmstd, explicit `-Cpanic=unwind` | 0 | 101 | no |

Limitations:

- The logs show exit codes, the panic message (printed in every Cranelift row),
  and that the `caught unwind probe` success marker was not printed. This does
  not establish whether the panic was caught or the payload check failed. The
  panic strategy in effect was not independently established, so this does not prove that
  unwinding is unsupported. The `clif` exit 134 (SIGABRT) is consistent with,
  but does not prove, upstream's panic-abort default.
- Passing `-Cpanic=unwind` explicitly did not change the recorded
  `clif-llvmstd` exit code or success-marker result.
- This does not identify the cause of the differing exit codes or test
  experimental unwinding builds, other targets, or optimization levels.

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
