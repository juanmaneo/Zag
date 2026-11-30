# mold linker experiment results

**Updated:** 2026-11-30  
**Status:** Linux x86_64 compatibility and linker-feature smoke tests; no recommendation to change rustc's linker default yet.

## Environment and method

- Host: Linux x86_64, 16 CPUs; Rust 1.102.0-nightly, Clang 23.1.5.
- Linkers: GNU ld 2.47, rustc's bundled LLD (rust-lld), mold 3.0.0 (`331ac66`), Wild (`fd95681`).
- Projects: `fd`, `ripgrep`, `bat`, and `tokei`; shallow checkouts under ignored `bench/projects/`.
- For each project, Cargo builds once to warm dependencies, then rebuilds the leaf crate once while the shim captures rustc's linker arguments and preserves the file inputs. Each linker gets one unmeasured replay, followed by eight measured replays per project/linker in a newly randomized linker order each round.
- `linker_ms` measures the Clang-driver-plus-linker process. `build_ms` is the separate Cargo leaf rebuild used to generate the object inputs; it is not included in linker timings.
- A `strace` identity check runs on the unmeasured replay and aborts if the selected linker did not execute. The corrected shim removes rustc's later `-fuse-ld=lld` before invoking Clang, so `ZAG_LD` wins. `lld` intentionally resolves to the toolchain's `gcc-ld/ld.lld` wrapper and `rust-lld` binary.
- Randomized order and per-linker warmups reduce fixed-order and first-use bias. CPU frequency, other host load, and filesystem caches are not controlled; these are repeated samples from one host/session, not independent cold runs.

Raw data: [`results/results.csv`](results/results.csv). Feature compatibility data: [`results/feature-smoke.csv`](results/feature-smoke.csv). TSan data: [`results/tsan-smoke.csv`](results/tsan-smoke.csv). Environment and revisions: [`results/env.txt`](results/env.txt).

| Project | GNU ld median (range) | LLD median (range) | mold median (range) | Wild median (range) | Binary bytes (ld / LLD / mold / Wild) |
|---|---:|---:|---:|---:|---:|
| fd | 392.5 ms (362–413) | 75.5 ms (63–81) | 70.5 ms (66–78) | 53.5 ms (48–58) | 4,127,104 / 4,127,104 / 4,127,104 / 4,127,104 |
| ripgrep | 662 ms (636–705) | 100.5 ms (89–112) | 109.5 ms (103–111) | 66.5 ms (61–71) | 30,786,704 / 30,786,704 / 30,786,704 / 30,786,704 |
| bat | 384.5 ms (357–405) | 75 ms (70–78) | 144.5 ms (75–212) | 63 ms (52–78) | 7,833,864 / 7,833,864 / 7,833,864 / 7,833,864 |
| tokei | 308 ms (287–336) | 77 ms (70–83) | 104.5 ms (94–245) | 59.5 ms (56–64) | 5,385,488 / 5,385,488 / 5,385,488 / 5,385,488 |

All 128 measured linker replays succeeded. The four binaries for each project have equal sizes in this run. The per-project medians and ranges are descriptive only: the GNU ld results are substantially slower, while mold is not consistently faster than LLD or Wild in this small workload set. The unusually wide mold ranges for `bat` and `tokei` reinforce that these samples do not establish a reliable performance ranking.

The benchmark does not cover a broad workload set, other architectures/distributions, or independent cold runs. Linker replay reuses identical saved object/library inputs and is more focused than timing a Cargo build. Host load and cache state remain uncontrolled. A publishable performance claim needs a larger, preselected workload set and repetitions across independent machines/sessions. These numbers replace the earlier invalid results: the old shim let rustc's later `-fuse-ld=lld` override the selected linker, so every old benchmark row had actually used LLD.

## Linker-feature smoke matrix

`feature-smoke.sh` compiled and ran a small Rust program with GNU ld, LLD, mold, and Wild. The 36 linker/feature cases produced 33 passes and three expected link failures. This is a compatibility smoke test, not a performance measurement:

| Feature | Check |
|---|---|
| Dynamic | ELF interpreter present; program runs |
| Fat LTO | `-C lto=fat -C codegen-units=1`; program runs |
| Static | `+crt-static`; no `PT_INTERP`; program runs |
| Section GC | explicit `--gc-sections`; program runs |
| Version script | export allowlist exposes `zag_exported`, hides `zag_hidden` |
| AddressSanitizer | deliberately triggered heap OOB is reported by ASan |
| Linker-plugin LTO, explicit plugin | `-C linker-plugin-lto=/usr/lib/LLVMgold.so -C lto=thin`; all linkers pass |
| Linker-plugin LTO, rustc auto mode | `-C linker-plugin-lto -C lto=thin`; LLD passes, GNU ld, mold, and Wild fail as expected |
| Linker-plugin LTO, Clang `-flto` | `-C linker-plugin-lto -C lto=thin -C link-arg=-flto`; all linkers pass |

Rustc's linker-plugin auto mode passes `-plugin-opt` arguments but does not supply a `-plugin` path. GNU ld reports `bad -plugin-opt option`; mold says the `-plugin` option was not provided; Wild reports that the LLVM-IR input has no linker plugin. LLD reads the LLVM bitcode natively and succeeds. Supplying the explicit `LLVMgold.so` path works with all four linkers. Adding `-flto` to the Clang link line also works with all four. Verbose Clang output suggests Clang then passes `-plugin <LLVMgold.so>` to the linker; this is an inference from that output, not checked against Clang's source.

mold does implement the LLVM linker-plugin interface (`mold/elf/lto.rs` loads a plugin from `-plugin`); the failing auto-mode case is about rustc/driver plugin discovery, not mold lacking plugin support. The explicit-plugin tests produced LLVM IR bitcode inputs (`-save-temps` verification in the direct-rustc probe).

Raw outcomes are in [`results/feature-smoke.csv`](results/feature-smoke.csv); per-case compiler and runtime logs remain under ignored `bench/feature-smoke/`.

## ThreadSanitizer smoke test

`tsan-smoke.sh` builds `std` with `-Zbuild-std=std,panic_abort` and `-Zsanitizer=thread`, then relinks the leaf program per linker. Plain prebuilt `std` is not ABI-compatible with this TSan probe, so the standard library must be instrumented too. The test intentionally creates a data race between two threads.

GNU ld, LLD, mold, and Wild all built distinct binaries and all four executions exited with TSan's expected status 66 while reporting `ThreadSanitizer: data race`. This confirms the linker outputs are distinct and pass this basic TSan check; it is not a broader sanitizer-compatibility certification. AddressSanitizer is covered in the feature matrix. MemorySanitizer and other targets/platforms have not been tested.

## Rustc linking smoke test

A direct `rustc` build of a small `std` binary successfully linked and ran with GNU ld, LLD, mold, and Wild, using `-C linker=clang -C link-arg=-fuse-ld=<linker>`.

The rustc UI linking suite was rerun with the corrected linker shim selected through `-C linker`:

```sh
ZAG_LD=/absolute/path/to/mold ./x.py test tests/ui/linking --stage 1 \
  --compiletest-rustc-args "-C linker=/absolute/path/to/experiments/linker-mold/ld-swap.sh" \
  --force-rerun
```

Result: **43 passed, 0 failed, 5 ignored**. No expected output was blessed or edited. The shim deliberately overrides any `-fuse-ld` value supplied by a test because rustc appends its own `-fuse-ld=lld` after `-C linker`; therefore the suite's explicit linker selections are also routed through mold. No actual non-Linux target link was performed; only `x86_64-unknown-linux-gnu` is installed in this environment.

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

1. The compatibility probes currently cover Linux x86_64 only. Test other ELF targets and macOS when suitable toolchains are available; determine whether mold's Mach-O support is mature enough.
2. Expand the benchmark workload set and run independent sessions/machines before making any general performance claim.
3. Evaluate linker distribution and default-selection policy against rustc's self-contained `rust-lld`, including whether users must install mold or rustup should ship it.
4. Discuss a default-linker proposal with the compiler team; this policy-level change likely needs an MCP. No rustc patch has been made.
5. Broaden sanitizer coverage; only ASan and this basic TSan race probe have been tested. MSan is untested.
