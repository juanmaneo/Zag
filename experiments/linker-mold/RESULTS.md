# mold linker experiment results

**Updated:** 2026-12-03
**Status:** Linux x86_64 compatibility, an aarch64 musl cross-architecture smoke test, a Mach-O link-only smoke test, and a reproduced mold crash (#1741). No recommendation to change rustc's linker default. Policy and distribution analysis: [`POLICY.md`](POLICY.md). Draft MCP: [`MCP-draft.md`](MCP-draft.md).

## Environment and method

- Host: Linux x86_64, 16 CPUs, 62 GiB RAM; Rust 1.102.0-nightly (`c82ce1563`), Clang 23.1.5.
- Linkers: GNU ld 2.47, rustc's bundled LLD (rust-lld, via `gcc-ld/ld.lld`), mold 3.0.0 (`331ac66`), Wild (`fd95681`).
- Projects: `fd`, `ripgrep`, `bat`, and `tokei`; shallow checkouts under ignored `bench/projects/`.
- For each project, Cargo builds once to warm dependencies, then rebuilds the leaf crate once while the shim captures rustc's linker arguments and preserves the file inputs. Each linker gets one unmeasured replay, followed by eight measured replays per project/linker in a newly randomized linker order each round.
- `linker_ms` measures the Clang-driver-plus-linker process. `build_ms` is the separate Cargo leaf rebuild used to generate the object inputs; it is not included in linker timings.
- A `strace` identity check runs on the unmeasured replay and aborts if the selected linker did not execute. The shim removes rustc's later `-fuse-ld=lld` before invoking Clang, so `ZAG_LD` wins. `lld` intentionally resolves to the toolchain's `gcc-ld/ld.lld` wrapper and `rust-lld` binary.
- Randomized order and per-linker warmups reduce fixed-order and first-use bias. CPU frequency, other host load, and filesystem caches are not controlled; these are repeated samples from one host, not independent cold runs.

Raw data: [`results/results.csv`](results/results.csv) (the 2026-12-03 rerun). Environment for that run: [`results/env.txt`](results/env.txt). Feature compatibility data: [`results/feature-smoke.csv`](results/feature-smoke.csv). TSan data: [`results/tsan-smoke.csv`](results/tsan-smoke.csv).

## Benchmark results

### Rerun, 2026-12-03 (current `results/results.csv`)

Run started 19:20 local time with `ZAG_BENCH_RUNS=8 sh bench.sh`. **The host was busy during this run** (other agents building; 1-minute load average 13–20 at sampled times on 16 CPUs), so these timings are inflated and noisier than the earlier run. Compare within the table only.

| Project | GNU ld median (range) | LLD median (range) | mold median (range) | Wild median (range) | Binary bytes (all four linkers) |
|---|---:|---:|---:|---:|---:|
| fd | 505.5 ms (422–1019) | 129 ms (72–299) | 109 ms (68–338) | 62 ms (42–255) | 4,127,104 |
| ripgrep | 1476 ms (1265–1574) | 310 ms (236–427) | 383 ms (333–500) | 207.5 ms (151–423) | 30,786,704 |
| bat | 597 ms (371–830) | 145 ms (60–240) | 265 ms (68–352) | 169 ms (55–289) | 7,833,864 |
| tokei | 270 ms (255–303) | 64 ms (59–68) | 91 ms (80–152) | 50.5 ms (47–62) | 5,385,488 |

### Earlier run, 2026-11-30 (quieter host; replaced in `results/`, kept in git history)

| Project | GNU ld median (range) | LLD median (range) | mold median (range) | Wild median (range) | Binary bytes (all four linkers) |
|---|---:|---:|---:|---:|---:|
| fd | 392.5 ms (362–413) | 75.5 ms (63–81) | 70.5 ms (66–78) | 53.5 ms (48–58) | 4,127,104 |
| ripgrep | 662 ms (636–705) | 100.5 ms (89–112) | 109.5 ms (103–111) | 66.5 ms (61–71) | 30,786,704 |
| bat | 384.5 ms (357–405) | 75 ms (70–78) | 144.5 ms (75–212) | 63 ms (52–78) | 7,833,864 |
| tokei | 308 ms (287–336) | 77 ms (70–83) | 104.5 ms (94–245) | 59.5 ms (56–64) | 5,385,488 |

### What the two runs support

- All 128 measured replays in the rerun succeeded (`status` = `OK`). Every project's four output binaries have identical byte sizes in both runs.
- The absolute times moved a lot between runs (ripgrep GNU ld 662 ms vs 1476 ms). Only the ordering is compared below.
- GNU ld is the slowest linker in every project in both runs.
- Wild has the lowest median in 7 of 8 project medians across the two runs; in the rerun, LLD is lower than Wild on `bat` (145 vs 169 ms).
- mold has a lower median than LLD on `fd` in both runs, and a higher median on `ripgrep`, `bat` and `tokei` in both runs.
- The wide mold ranges for `bat` and `tokei` in the earlier run, and for `bat` in the rerun, show that single-host samples are not stable enough to rank the linkers.

These samples do not establish a performance ranking, and they should not be cited as a general claim. They cover four projects on one host. The linker replay reuses identical saved object inputs, which is more focused than timing a Cargo build. A publishable performance claim needs a larger preselected workload set, repetitions across independent machines or sessions, and a quiet host.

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

Rustc's linker-plugin auto mode passes `-plugin-opt` arguments but does not supply a `-plugin` path. GNU ld reports `bad -plugin-opt option`; mold says the `-plugin` option was not provided; Wild reports that the LLVM-IR input has no linker plugin. LLD reads the LLVM bitcode natively and succeeds. Supplying the explicit `LLVMgold.so` path works with all four linkers. Adding `-flto` to the Clang link line also works with all four.

mold does implement the LLVM linker-plugin interface (`mold/elf/lto.rs` loads a plugin from `-plugin`); the failing auto-mode case is about rustc's driver plugin discovery, not mold lacking plugin support. Raw outcomes are in [`results/feature-smoke.csv`](results/feature-smoke.csv); per-case logs remain under ignored `bench/feature-smoke/`.

## ThreadSanitizer smoke test

`tsan-smoke.sh` builds `std` with `-Zbuild-std=std,panic_abort` and `-Zsanitizer=thread`, then relinks the leaf program per linker. The test intentionally creates a data race between two threads. GNU ld, LLD, mold, and Wild all built distinct binaries and all four executions exited with TSan's expected status 66 while reporting `ThreadSanitizer: data race`. This is not a broader sanitizer-compatibility certification.

## MemorySanitizer linker smoke test (2026-12-03)

Command: `sh experiments/linker-mold/msan-smoke.sh`. The script compiles a small C program using Clang's `-fsanitize=memory` (PIE), which reads a freshly allocated, uninitialized integer. With Clang 23.1.5's installed x86_64 MSan runtime, GNU ld 2.47, LLD 23.1.5, mold 3.0.0 (`331ac66`), and Wild (`fd95681`) each linked the binary; all four executions exited 1 and reported `MemorySanitizer: use-of-uninitialized-value`. Logs are in ignored `bench/msan/`.

This closes the basic MSan link/runtime smoke-test gap on x86_64 Linux. It tests Clang C instrumentation and linker output, not Rust's MSan-instrumented standard library or cross-platform sanitizer compatibility.

## Rustc linking smoke test and UI suite

A direct `rustc` build of a small `std` binary linked and ran with GNU ld, LLD, mold, and Wild, using `-C linker=clang -C link-arg=-fuse-ld=<linker>`.

The rustc UI linking suite was run with the corrected linker shim selected through `-C linker`:

```sh
ZAG_LD=/absolute/path/to/mold ./x.py test tests/ui/linking --stage 1 \
  --compiletest-rustc-args "-C linker=/absolute/path/to/experiments/linker-mold/ld-swap.sh" \
  --force-rerun
```

Result: **43 passed, 0 failed, 5 ignored**. No expected output was blessed or edited. The shim deliberately overrides any `-fuse-ld` value supplied by a test, because rustc appends its own `-fuse-ld=lld` after `-C linker`. The suite's explicit linker selections are therefore also routed through mold. This is a caveat for interpreting the UI result: it tests mold as a replacement for every link in the suite, not the suite's intended LLD selections.

## Direct `-C linker=<mold>` (new, 2026-12-03)

Probed with a hello-world program on the installed nightly (`bench/direct/`, not committed):

| Invocation | Result |
|---|---|
| `-C linker=<mold>` | fails: `mold: fatal: unknown -m argument: 64` |
| `-C linker=<mold> -C linker-features=-lld` | fails with the same `-m64` error |
| `-C linker=<mold> -C linker-flavor=ld` | fails: `library not found: rt`; GNU ld with the same flavor fails with `cannot find -lgcc_s` |
| `-C linker=clang -C link-arg=-fuse-ld=<mold>` | works; the output `.comment` reports `mold 3.0.0`; `rustc --print link-args` shows no `-fuse-ld=lld` and no `-B gcc-ld` |

Direct use of mold needs a C driver with `-fuse-ld` today. With the target's default flavor, rustc passes cc-driver arguments that mold rejects. See [`POLICY.md`](POLICY.md) for the policy consequences.

## Platform coverage (new, 2026-12-03)

Checked on this host without installing packages.

| Platform | Status | Evidence |
|---|---|---|
| x86_64 Linux glibc ELF | tested | benchmark, feature matrix, ASan, TSan, UI suite |
| aarch64 Linux musl static ELF | smoke tested under QEMU user mode | `aarch64-musl-smoke.sh`: ld.lld, mold, Wild each link `hello` with `-C linker=clang -C link-arg=--target=aarch64-linux-musl`; each binary's `.comment` matches the expected linker and prints `sum=55` under `qemu-aarch64` |
| aarch64 Linux glibc / dynamic | not tested | `aarch64-linux-gnu-gcc`, `-ld` and `/usr/aarch64-linux-gnu` sysroot missing |
| arm64 macOS Mach-O | link-only smoke test | `macho-link-smoke.sh`: mold (as `ld64.mold`) links a stub-libSystem arm64 executable (`MH_EXECUTE`, `ARM64`); not run |
| x86_64 macOS, iOS, Rosetta | not tested | no macOS host, no Apple `ld64`, no Rosetta or iOS simulator |
| 32-bit, PowerPC, RISC-V, LoongArch | not tested | no cross toolchains installed |

Installed and usable here: `qemu-aarch64`, `qemu-x86_64`, `zig`, `ld64.lld`, `llvm-objdump`, `llvm-readobj`, `x86_64-linux-musl-gcc`, and the installed `aarch64-unknown-linux-musl` target. Missing: `aarch64-linux-gnu-gcc`/`-ld`, an aarch64 glibc sysroot, Apple `ld64`, `lipo`, `rcodesign`, and any macOS host. Nothing was installed for this experiment.

mold's own ELF test-suite (`mold/tests/lib.rs`) was not run. It needs cross compilers and QEMU for other targets; the aarch64 glibc case is blocked by the missing cross gcc. mold's Mach-O suite (`mold/tests/macho.rs`) needs macOS, Rosetta, or iOS simulators.

## Mach-O maturity (new, assessed 2026-12-03)

Source (verified by reading `mold/macho/` at 331ac66):

- 77 files, 71 Rust files, about 44.6k lines. Feature areas are present by name: chained fixups, export trie, code signature, Objective-C, dead stripping, ICF, DTrace, TAPI, LTO, DWARF, thunks, TLS, and a bundle hook (`macho/c/` has prebuilt `bundle-hook-{arm64,x86_64}.o` objects).
- Architectures: `cmdline.rs` reports support for `arm64` and `x86_64`.
- `macho/chunks/README.md` documents the output-chunk design.

Tracker (fetched live; paraphrased):

- **#863** (2024): mold does not support macOS; its macOS version is no longer maintained; use Apple's linker. Written before the Rust rewrite.
- **#1655** (Sep 2026): the maintainer describes the Rust rewrite as largely complete. Nothing in the thread establishes Mach-O runtime support.
- **#1741** (open): a panic in an ELF path (see the next section), not a Mach-O issue.

Assessment (inference, not verified on macOS): the Mach-O code is substantial and was rewritten with the rest of mold, and a link-only test succeeds here. There is no evidence in this environment that the binaries run on macOS, and the maintainer's own 2024 statement says macOS is not supported. Mach-O should be excluded from any default-linker policy. The link-only result is a smoke test of the writer, not of runtime correctness.

LLD rejects the same hand-written stub `libSystem.tbd` with `unsupported file type`, while mold accepts it. We did not determine why, so this is an open item, not a finding about LLD's TAPI support.

## mold crash on section symbols with `SHN_ABS` (#1741, reproduced)

Issue #1741 reports a panic while linking Ruby's `miniruby`. The reproduction script `repro-section-abs.py` compiles a valid PIC object, rewrites every `STT_SECTION` symbol to `SHN_ABS`, and links it with each linker:

- Unpatched object: links and runs with mold, GNU ld, LLD, and Wild (exit 0).
- Patched object: **mold aborts** with `panicked at elf/input_files.rs:2009:35: called Option::unwrap() on a None value`. GNU ld, LLD and Wild reject the object with diagnostics (`relocation ... against absolute symbol`, `cannot refer to absolute symbol`, `Cannot apply relocation`).

The panic is the `shndx.unwrap()` for `STT_SECTION` symbols in `elf/input_files.rs`, where `esym.is_abs()` makes `shndx` `None`. The fix commits cited in the issue (9aaec85, 2f4e603, a6c0c38) are absent from this grafted checkout (its history is one commit), so the fix is unverified here. The synthetic object is not necessarily what real Ruby objects look like; whether real objects hit this path, and whether GNU ld accepts them, is unverified.

## Rustc integration findings (pinned `vendor/rust` revision)

- On the installed nightly, `x86_64-unknown-linux-gnu` uses the `gnu-lld-cc` flavor with a self-contained `rust-lld`. This comes from bootstrap's `default_linux_linker_overrides`; `rust.lld = false` disables it.
- `add_lld_args` adds `-B<sysroot>/gcc-ld` and `-fuse-ld=lld` for every non-wasm target whose flavor uses LLD. The experiment's shim must strip that flag.
- `LinkerFeatures` has only `CC` and `LLD`; there is no mold feature and no discovery. `-C linker-features=-lld` is stable only on `x86_64-unknown-linux-gnu`; `+lld` is unstable.

The full analysis, including the distribution comparison, is in [`POLICY.md`](POLICY.md).

## Remaining work

1. Test aarch64 glibc and dynamic linking once a cross gcc and sysroot exist; run mold's own ELF test-suite for at least x86_64 glibc.
2. Verify the #1741 fix in a checkout that contains the fix commits, and re-run `repro-section-abs.py`.
3. Mach-O: runtime testing needs a macOS arm64 host (or Rosetta for x86_64). Until then Mach-O stays out of scope.
4. Expand the benchmark workload set and run on a quiet host in independent sessions before making any performance claim.
5. Broaden sanitizer coverage beyond the basic x86_64 Clang C MSan probe; Rust MSan and other target/runtime combinations remain untested.
6. Decide whether to file the MCP in [`MCP-draft.md`](MCP-draft.md); it is not ready until the blockers listed there are cleared.
