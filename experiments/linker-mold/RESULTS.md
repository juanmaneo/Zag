# mold linker experiment results

**Updated:** 2026-11-30  
**Status:** Linux x86_64 compatibility smoke test; no recommendation to change rustc's linker default yet.

## Environment and method

- Host: Linux x86_64, 16 CPUs; Rust 1.102.0-nightly, Clang 23.1.5.
- Linkers: GNU ld 2.47, system LLD, mold 3.0.0 (`331ac66`), Wild (`fd95681`).
- Projects: `fd`, `ripgrep`, `bat`, and `tokei`; shallow checkouts under ignored `bench/projects/`.
- For each project, Cargo builds once to warm dependencies, then rebuilds the leaf crate once while the shim captures rustc's linker arguments and preserves the file inputs. Each linker gets one unmeasured replay, followed by eight measured replays per project in a newly randomized linker order each round.
- `linker_ms` measures the Clang-driver-plus-linker process. `build_ms` is the separate Cargo leaf rebuild used to generate the object inputs; it is not included in linker timings.
- Randomized order and per-linker warmups reduce fixed-order and first-use bias. CPU frequency, other host load, and filesystem caches are not controlled; these are repeated samples from one host/session, not independent cold runs.

Raw data: [`results/results.csv`](results/results.csv). Feature compatibility data: [`results/feature-smoke.csv`](results/feature-smoke.csv). Environment and revisions: [`results/env.txt`](results/env.txt).

| Project | GNU ld median (range) | LLD median (range) | mold median (range) | Wild median (range) | Binary bytes |
|---|---:|---:|---:|---:|---:|
| fd | 79 ms (75–84) | 81.5 ms (77–85) | 79 ms (76–94) | 80.5 ms (74–83) | 4,132,336 |
| ripgrep | 107 ms (102–117) | 105.5 ms (101–112) | 106.5 ms (103–109) | 109.5 ms (102–115) | 31,267,456 |
| bat | 73.5 ms (69–82) | 72.5 ms (69–77) | 71.5 ms (69–90) | 73.5 ms (72–84) | 7,838,360 |
| tokei | 83 ms (79–97) | 80.5 ms (79–91) | 78 ms (77–92) | 84 ms (78–87) | 5,412,272 |

All 128 measured linker replays succeeded. Executable size was identical across linkers within each project.

## Interpretation and caveats

The link times remain close and ranges overlap substantially. Mold is not consistently faster than LLD or system GNU ld: medians differ by only a few milliseconds, while several within-linker ranges are wider. This small sample does **not** establish a meaningful performance advantage; do not cite it as a general performance claim or compare it to maintainer-run benchmarks. It establishes that the four real projects link successfully on this Linux host with the tested revisions and arguments.

The benchmark still does not cover a broad workload set, other architectures/distributions, or independent cold runs. Linker replay reuses identical saved object/library inputs and is more focused than timing a Cargo build. The randomized order is an improvement over the original fixed order, but host load and cache state remain uncontrolled. A publishable performance claim needs a larger, preselected workload set and repetitions across independent machines/sessions.

The initial one-sample CSV and the earlier interrupted full-Cargo timings were replaced; current `results.csv` contains 128 linker-only samples (four projects × four linkers × eight rounds).

## Linker-feature smoke matrix

`feature-smoke.sh` compiled and ran a small Rust program with GNU ld, LLD, mold, and Wild. All 24 linker/feature combinations passed. The matrix is intentionally a compatibility smoke test, not a performance measurement:

| Feature | Check |
|---|---|
| Dynamic | ELF interpreter present; program runs |
| Fat LTO | `-C lto=fat -C codegen-units=1`; program runs |
| Static | `+crt-static`; no `PT_INTERP`; program runs |
| Section GC | explicit `--gc-sections`; program runs |
| Version script | export allowlist exposes `zag_exported`, hides `zag_hidden` |
| AddressSanitizer | deliberately triggered heap OOB is reported by ASan |

Raw outcomes are in [`results/feature-smoke.csv`](results/feature-smoke.csv); per-case compiler and runtime logs remain under the ignored `bench/feature-smoke/` directory. LTO here is rustc's regular fat-LTO path; this does not test linker-plugin LTO.

## Rustc linking smoke test

A direct `rustc` build of a small `std` binary successfully linked and ran with each of GNU ld, LLD, mold, and Wild, using `-C linker=clang -C link-arg=-fuse-ld=<linker>`.

The rustc UI linking suite was run with a linker shim selected through `-C linker`; the shim adds mold through Clang, without injecting a global `-C link-arg` that leaks into explicit alternate linkers:

```sh
ZAG_LD=/absolute/path/to/mold ./x.py test tests/ui/linking --stage 1 \
  --compiletest-rustc-args "-C linker=/absolute/path/to/experiments/linker-mold/ld-swap.sh" \
  --force-rerun
```

Result: **43 passed, 0 failed, 5 ignored**. This includes the previously excluded `msvc-callconv-export-prefixes` test; no expected output was blessed or edited. The wrapper avoids passing Clang's `-fuse-ld` option to test cases that explicitly select `rust-lld`. Only `x86_64-unknown-linux-gnu` is installed in this environment, so no actual non-host target or non-Linux link was run.

## Rustc integration findings (pinned `vendor/rust` revision)

- `x86_64-unknown-linux-gnu` ordinarily uses a GNU C/C++ driver flavor (`Cc::Yes`, `Lld::No`) in `compiler/rustc_target/src/spec/targets/x86_64_unknown_linux_gnu.rs`.
- Current bootstrap sources select self-contained LLD for `x86_64-unknown-linux-gnu` by default. The `rust.lld` setting controls whether LLD is built/enabled; `CFG_DEFAULT_LINKER_SELF_CONTAINED_LLD_CC` makes `rustc_target/src/spec/base/linux_gnu.rs` select GNU C-driver + LLD flavor and the self-contained linker component. The change tracker says `rust.lld` now defaults to true for this target, making `rust-lld` the default starting at stage 1 unless overridden.
- `rustc_codegen_ssa::back::link::linker_and_flavor` resolves explicit `-C linker`/`-C linker-flavor` before target settings, adjusts the flavor according to `-C linker-features`, and otherwise derives a linker from the selected flavor. `-C linker-features=-lld` can request the non-LLD flavor; this is stable only on x86_64 Linux. `+lld` remains unstable and requires `-Z unstable-options`.
- `LinkerFeatures` currently models `CC` and `LLD`; it has no “mold” feature or automatic discovery/distribution mechanism. A mold default proposal must account for existing self-contained `rust-lld` behavior and how rustc obtains mold, not just change a linker name.

Relevant sources at the vendored revision:

- `compiler/rustc_codegen_ssa/src/back/link.rs` (`linker_and_flavor`, around lines 1890-1995)
- `compiler/rustc_target/src/spec/base/linux_gnu.rs`
- `compiler/rustc_target/src/spec/targets/x86_64_unknown_linux_gnu.rs`
- `compiler/rustc_target/src/spec/mod.rs` (`LinkerFeatures`)
- `compiler/rustc_session/src/config.rs` (`LinkerFeaturesCli` stability checks)
- `src/bootstrap/src/core/config/toml/target.rs` (`default_linux_linker_overrides`)
- `src/bootstrap/src/core/config/config.rs` (bootstrap linker selection)

## Remaining work

1. Benchmark controls improved (per-linker warmups and randomized round order), but the workload set and host/session count are still too small for a general performance claim.
2. The Linux x86_64 feature smoke matrix passes for fat LTO, static/dynamic linking, version scripts, section GC, and ASan. Still test linker-plugin LTO, sanitizers beyond ASan, other ELF targets, and macOS when suitable toolchains are available.
3. The compiletest injection issue is resolved for the linking UI suite using `ld-swap.sh`; the full suite passes without skipping the explicit Windows/MSVC case. Broader cross-target compatibility remains untested because no non-host targets/toolchains are installed here.
4. Discuss distribution/default policy with the compiler team; changing the default likely needs an MCP. No rustc patch has been made.
