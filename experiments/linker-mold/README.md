# Experiment: mold as default linker

Goal: show whether [mold](https://github.com/rui314/mold) can be the default
Linux linker for rustc without regressions. See `README.md` section 8.

## Status

- [ ] Build mold from source (`cargo build --release` in a mold checkout)
- [ ] Manual baseline with `.cargo/config.toml` (`-fuse-ld=mold`)
- [ ] Benchmark harness: LLD vs mold vs Wild on 3-5 real Rust projects
- [ ] Run rustc UI tests that involve linking, with mold as linker
- [ ] Read `rust-lld` default + `-Zlinker-features` code in `compiler/rustc_codegen_ssa`
- [ ] Write up results; decide whether an MCP is needed

## Notes

Record findings in `NOTES.md` as you go. Patches against `vendor/rust` land as
format-patch series in `patches/linker-mold/`.
