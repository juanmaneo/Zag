# Experiment: mold as default linker

Goal: show whether [mold](https://github.com/rui314/mold) can be the default
Linux linker for rustc without regressions. See `README.md` section 8.

## Status

- [x] Build mold from source (`cargo build --release` in a mold checkout); mold 3.0.0 builds
- [x] Manual Clang `-fuse-ld=<path>` smoke test for GNU ld, LLD, mold, and Wild
- [x] Benchmark harness on four real Rust projects; five linker-only replays per project/linker in `RESULTS.md`
- [x] Direct `rustc` std-binary smoke tests and stage1 linking UI suite with mold; one Windows/MSVC cross-target test excluded because global linker flags are not applicable (details in `RESULTS.md`)
- [x] Read rustc's current `rust-lld` default and `-C linker-features` code; findings in `RESULTS.md`
- [x] Write initial results: current samples show no meaningful linker winner; no default-change recommendation yet
- [ ] Improve benchmark controls/workload diversity before making performance claims
- [ ] Resolve cross-target linker-flag injection and test additional linker features/targets
- [ ] Discuss distribution/default policy with the compiler team; determine whether an MCP is needed

## Notes

Record findings in [`RESULTS.md`](RESULTS.md). The harness and raw measurements are `bench.sh`, `ld-swap.sh`, and `results/`. The ignored `bench/` directory contains local project checkouts and logs. Patches against `vendor/rust` land as format-patch series in `patches/linker-mold/`.
