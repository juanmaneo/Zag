# mold linker experiment results

**Updated:** 2026-11-30  
**Status:** Linux x86_64 compatibility smoke test; no recommendation to change rustc's linker default yet.

## Environment and method

- Host: Linux x86_64, 16 CPUs; Rust 1.102.0-nightly, Clang 23.1.5.
- Linkers: GNU ld 2.47, system LLD, mold 3.0.0 (`331ac66`), Wild (`fd95681`).
- Projects: `fd`, `ripgrep`, `bat`, and `tokei`; shallow checkouts under ignored `bench/projects/`.
- For each project, Cargo builds once to warm dependencies, then rebuilds the leaf crate once while the shim captures rustc's linker arguments and preserves the file inputs. The harness replays that same command/input set five times per linker.
- `linker_ms` measures the Clang-driver-plus-linker process. `build_ms` is the separate Cargo leaf rebuild used to generate the object inputs; it is not included in linker timings.
- The harness runs linkers in a fixed order and does not isolate CPU or filesystem caches. All samples are one host/session, not independent cold runs.

Raw data: [`results/results.csv`](results/results.csv). Environment and revisions: [`results/env.txt`](results/env.txt).

| Project | GNU ld median (range) | LLD median (range) | mold median (range) | Wild median (range) | Binary bytes |
|---|---:|---:|---:|---:|---:|
| fd | 64 ms (61–65) | 62 ms (61–66) | 62 ms (61–67) | 62 ms (60–64) | 4,132,336 |
| ripgrep | 84 ms (82–86) | 84 ms (83–88) | 83 ms (82–91) | 85 ms (81–86) | 31,267,456 |
| bat | 58 ms (56–59) | 59 ms (53–60) | 58 ms (57–59) | 57 ms (56–60) | 7,838,360 |
| tokei | 63 ms (63–64) | 63 ms (62–66) | 62 ms (62–66) | 62 ms (61–67) | 5,412,272 |

All 80 linker replays succeeded. Executable size was identical across linkers within each project.

## Interpretation and caveats

The link times are tightly grouped and differences are around the measurement noise floor. This small sample does **not** show a meaningful mold advantage over LLD or system GNU ld; do not cite it as a general performance claim or compare it to maintainer-run benchmarks. It only establishes that these projects link successfully on this Linux host with the tested revisions and arguments.

The benchmark does not cover rustc's complete linker-argument surface, other architectures/distributions, LTO, sanitizer builds, static linking, or macOS. Linker replay reuses identical saved object/library inputs and is more focused than timing a Cargo build, but the fixed linker order and shared host caches limit conclusions. A publishable performance claim needs a controlled, larger workload set and independently repeated runs.

The initial one-sample CSV and the earlier interrupted full-Cargo timings were replaced; current `results.csv` contains 80 linker-only samples.

## Rustc linking smoke test

A direct `rustc` build of a small `std` binary successfully linked and ran with each of GNU ld, LLD, mold, and Wild, using `-C linker=clang -C link-arg=-fuse-ld=<linker>`.

The rustc UI linking suite was run with mold injected into compiletest's rustc arguments:

```sh
./x.py test tests/ui/linking --stage 1 \
  --compiletest-rustc-args "-C linker=clang -C link-arg=-fuse-ld=/absolute/path/to/mold" \
  --test-args "--skip msvc-callconv-export-prefixes" --force-rerun
```

Result: **39 passed, 0 failed, 5 ignored**. The first full attempt had four expected-stderr mismatches, all revisions of `msvc-callconv-export-prefixes.rs`: that cross-target test explicitly uses `rust-lld`, while the blanket injected Clang `-fuse-ld` argument caused rust-lld to warn about an unknown option. The rerun excluded that Windows/MSVC-specific test; no expectations were blessed or edited. The test suite's other ignored cases remain ignored by their own directives.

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

1. Expand and control the benchmark before making a performance claim; current measurements show no clear winner.
2. Exercise wider linker behavior (LTO, static/dynamic, version scripts, `--gc-sections`, sanitizers) and other supported environments.
3. Resolve the test harness's blanket linker-argument injection for cross-target tests before claiming the entire UI suite is mold-compatible; the single excluded MSVC test is unrelated to Linux mold support.
4. Discuss distribution/default policy with the compiler team; changing the default likely needs an MCP. No rustc patch has been made.
