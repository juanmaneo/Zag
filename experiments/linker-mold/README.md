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
- [ ] Test additional ELF targets, macOS/Mach-O, and more sanitizers; only x86_64 Linux is installed here
- [ ] Discuss distribution/default policy with the compiler team; determine whether an MCP is needed

## Notes

Record findings in [`RESULTS.md`](RESULTS.md). The benchmark and feature harnesses are `bench.sh` and `feature-smoke.sh`; `tsan-smoke.sh` checks a basic ThreadSanitizer race case. `ld-swap.sh` is the linker wrapper and removes rustc's later `-fuse-ld=lld` so the selected `ZAG_LD` actually runs. Raw measurements are under `results/`. The ignored `bench/` directory contains local project checkouts and logs. Patches against `vendor/rust` land as format-patch series in `patches/linker-mold/`.
