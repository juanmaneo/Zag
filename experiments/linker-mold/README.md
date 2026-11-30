# Experiment: mold as default linker

Goal: show whether [mold](https://github.com/rui314/mold) can be the default
Linux linker for rustc without regressions. See `README.md` section 8.

## Status

- [x] Build mold from source (`cargo build --release` in a mold checkout); mold 3.0.0 builds
- [x] Manual Clang `-fuse-ld=<path>` smoke test for GNU ld, LLD, mold, and Wild
- [x] Benchmark harness on four real Rust projects; eight randomized linker-only replays per project/linker in `RESULTS.md`
- [x] Direct `rustc` std-binary smoke tests and full stage1 linking UI suite with mold (43 passed, 0 failed, 5 ignored); linker-shim injection also passes the explicit Windows/MSVC test (details in `RESULTS.md`)
- [x] Read rustc's current `rust-lld` default and `-C linker-features` code; findings in `RESULTS.md`
- [x] Write initial results: current samples show no meaningful linker winner; no default-change recommendation yet
- [x] Improve benchmark controls with per-linker warmups and randomized order; 128 replays across four projects, still too small for performance claims
- [x] Exercise LTO, static/dynamic, version scripts, `--gc-sections`, and ASan with all four linkers; full matrix in `RESULTS.md`
- [ ] Test linker-plugin LTO, additional sanitizers and targets/platforms; only x86_64 Linux is installed here
- [ ] Discuss distribution/default policy with the compiler team; determine whether an MCP is needed

## Notes

Record findings in [`RESULTS.md`](RESULTS.md). The benchmark and feature harnesses are `bench.sh` and `feature-smoke.sh`; `ld-swap.sh` is the linker wrapper. Raw measurements are under `results/`. The ignored `bench/` directory contains local project checkouts and logs. Patches against `vendor/rust` land as format-patch series in `patches/linker-mold/`.
