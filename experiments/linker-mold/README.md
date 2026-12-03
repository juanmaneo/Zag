# Experiment: mold as default linker

Goal: show whether [mold](https://github.com/rui314/mold) can be the default
Linux linker for rustc without regressions. See `README.md` section 8.

## Status

- [x] Build mold from source (`cargo build --release` in a mold checkout); mold 3.0.0 builds
- [x] Manual Clang `-fuse-ld=<path>` smoke test for GNU ld, LLD, mold, and Wild
- [x] Benchmark four real Rust projects; eight randomized linker-only replays per project/linker, with `strace` identity checks
- [x] Direct `rustc` std-binary smoke tests and full stage1 linking UI suite through the corrected mold shim (43 passed, 0 failed, 5 ignored); no expected output was blessed
- [x] Read rustc's current `rust-lld` default and `-C linker-features` code; findings in `RESULTS.md`
- [x] Re-run invalidated benchmark/UI/TSan results after fixing shim argument precedence; updated data in `RESULTS.md`
- [x] Exercise regular and linker-plugin LTO, static/dynamic, version scripts, `--gc-sections`, ASan, and a TSan race probe with all four linkers; full matrix in `RESULTS.md`
- [x] Re-run the four-project benchmark (2026-12-03, contended host); 128/128 replays OK, output sizes identical across linkers; see `RESULTS.md`
- [x] Smoke-test aarch64 musl ELF (`aarch64-musl-smoke.sh`, run under `qemu-aarch64`); aarch64 glibc not tested
- [x] Link-only Mach-O check with mold as `ld64.mold` (`macho-link-smoke.sh`); no macOS runtime test
- [x] Reproduce mold #1741 (`SHN_ABS` section symbol panic) with `repro-section-abs.py`; upstream fix not verified
- [x] Write default-linker policy (`POLICY.md`) and MCP draft (`MCP-draft.md`); the draft is not ready to file
- [x] Smoke-test Clang C MemorySanitizer with four linkers on x86_64 Linux (`msan-smoke.sh`); Rust MSan remains untested
- [ ] Test aarch64 glibc and a real macOS runtime; only x86_64 Linux and qemu-aarch64 are available here
- [ ] Discuss the distribution/default policy with the compiler team and decide whether to file the MCP (`MCP-draft.md`)

## Notes

Record findings in [`RESULTS.md`](RESULTS.md). The benchmark and feature harnesses are `bench.sh` and `feature-smoke.sh`; `tsan-smoke.sh` checks a basic ThreadSanitizer race case. `ld-swap.sh` is the linker wrapper and removes rustc's later `-fuse-ld=lld` so the selected `ZAG_LD` actually runs. Raw measurements are under `results/`. The ignored `bench/` directory contains local project checkouts and logs. Patches against `vendor/rust` land as format-patch series in `patches/linker-mold/`.

Additional scripts:

- `POLICY.md`: current default-linker analysis, option table, and distribution (bundled vs system) recommendation.
- `MCP-draft.md`: draft Major Change Proposal for an opt-in `mold` linker. Not ready to file; see its blockers section.
- `repro-section-abs.py <work-dir>`: builds a PIC object with a section symbol patched to `SHN_ABS` (#1741) and links it with GNU ld, LLD, mold, and Wild. Pass a directory under `bench/` so the output stays out of git.
- `aarch64-musl-smoke.sh`: links a static aarch64 musl hello program with LLD, mold, and Wild, then runs each under `qemu-aarch64`. Writes to the ignored `bench/aarch64-musl/`.
- `macho-link-smoke.sh`: links an arm64-apple-macos object with mold as `ld64.mold`. Writes to the ignored `bench/macho/`. It is link-only; nothing runs.
- `msan-smoke.sh`: links and runs a Clang C MemorySanitizer uninitialized-read probe with GNU ld, LLD, mold, and Wild. Writes logs and binaries to the ignored `bench/msan/`.
