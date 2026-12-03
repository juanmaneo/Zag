# MCP draft: mold as an opt-in self-contained linker on x86_64 Linux

Status: **draft, not filed, not ready to file.** Open blockers are listed below. A human files any MCP; this document is a working draft for review.

Related analysis: [`POLICY.md`](POLICY.md). Measurements and caveats: [`RESULTS.md`](RESULTS.md).

## Summary

Add a way for `x86_64-unknown-linux-gnu` to select mold as a bundled, self-contained linker, in the same way `rust-lld` and `gcc-ld/` are bundled today. The proposal does **not** change the default linker. It adds an explicit opt-in that rustc can carry through `-C linker-features`, and bundles the binary in the `rustc` component.

Why an MCP and not just a PR: a new stable value for a `-C` option and a new bundled third-party binary are both changes the compiler team needs to agree on. A default change would be a further MCP.

## Motivation

- rustc already defaults to a self-contained LLD on this target (bootstrap `default_linux_linker_overrides`; target flavor `gnu-lld-cc`). Linker time matters for large Rust builds; whether mold would help more than LLD is not established by our data (see below).
- Today mold can be used only by hand: `RUSTFLAGS="-C linker=clang -C link-arg=-fuse-ld=/path/to/mold"`. Direct `-C linker=<mold>` fails because rustc passes cc-driver arguments (`-m64`, `-Wl,…`) that mold rejects (see `POLICY.md`).
- Measured here (`RESULTS.md`): mold links all four benchmark projects and passes the feature smoke matrix, the stage1 linking UI suite (43 passed, 0 failed, 5 ignored, through the shim), and a cross-architecture aarch64 musl static run under QEMU.

## Proposed change

1. **Linker selection.** Add a `mold` value for `-C linker-features` (stable on `x86_64-unknown-linux-gnu` only) or, alternatively, a new linker flavor. The stability and tracking rules follow `-lld` in `compiler/rustc_session/src/config.rs`. `linker_features` is untracked today; the proposal should decide whether this option needs tracking.
2. **Flag handling.** When selected, `add_lld_args` (`compiler/rustc_codegen_ssa/src/back/link.rs`) must not add `-fuse-ld=lld`. It should pass `-fuse-ld=<path to bundled mold>` to the cc driver, or call mold directly with ld-style arguments. This is the main code risk, because the cc-driver and ld-style argument sets differ.
3. **Distribution.** Copy the binary into `lib/rustlib/<target>/bin/` (`src/bootstrap/src/core/build_steps/dist.rs`, next to `gcc-ld/`), built by a new bootstrap step gated on a `rust.mold` config (default off).
4. **No default change.** `default_linux_linker_overrides` is unchanged.

## Drawbacks and risks

- **Crash on a valid-looking input (#1741, open).** mold 3.0.0 panics at `elf/input_files.rs` (line 2009 at 331ac66, `shndx.unwrap()` on a section symbol with `SHN_ABS`). Reproduced with `repro-section-abs.py`: mold aborts, while GNU ld, LLD and Wild reject the same synthetic object with diagnostics. Whether real-world objects (the issue cites Ruby's `miniruby`) trigger it in the same way is not verified here. The fix commits cited in the issue are not in our checkout.
- **Mach-O is not in scope.** mold's `macho/` backend is large (77 files, about 44.6k lines) and links a stub-libSystem arm64 executable here, but it has not been run on macOS. Upstream's 2024 issue (#863) says mold does not support macOS; the 2026 rewrite note (#1655) does not say Mach-O is supported. This proposal is Linux-only. Inference, not verified.
- **Performance is not established.** Four projects, one host, and the 2026-12-03 rerun under heavy load. GNU ld is slowest in both runs. Wild has the lowest median in 7 of 8 project medians across the two runs (not `bat` in the 2026-12-03 rerun). mold has a lower median than LLD only on `fd`, in both runs. Not enough to justify a default change.
- **Maintenance.** A new bundled third-party binary needs a version policy, security response and MSRV tracking on the rustc release train. mold is MIT-licensed, so licensing is not an obstacle.
- **Size.** Unstripped local builds: mold 35.8 MB. Stripped size still to be measured.
- **Coverage gaps.** Only x86_64 Linux glibc (full) and aarch64 musl static (smoke) were tested. No aarch64 glibc or dynamic linking, no 32-bit, no PowerPC/RISC-V/LoongArch, no mold ELF test-suite run.

## Alternatives

- **A (current).** Keep `rust-lld`; users opt in with `-C linker=clang -C link-arg=-fuse-ld=...`. No MCP. This is the recommended state until the blockers below are cleared.
- **Wrapper script (documentation only).** The same behaviour as the experiment's `ld-swap.sh`. No MCP.
- **System discovery.** Use a `mold` found on `PATH`. Rejected: host-dependent output and no precedent in rustc.
- **Default change.** Making mold the default on this target. Not proposed in this MCP. It would need its own MCP after the blockers are resolved.

## Blockers before filing

1. Confirm the #1741 fix in a mold checkout that contains commits after the reported crash, and re-run the reproduction.
2. Run mold's own ELF test-suite on at least x86_64 glibc, or document why not.
3. Larger preselected benchmark set, with repetitions in independent sessions on a quiet host.
4. Stripped-binary size measurement and a bootstrap build with `rust.mold` to verify the dist layout.
5. Decide who maintains a bundled mold (rustc team vs. an external tool owner).

## Unresolved questions

- Should the opt-in be a `-C linker-features` value (matching `-lld`) or a new `-C linker-flavor`?
- Is `-C linker=<path>` with an ld-style flavor worth supporting, given the driver search-path issue seen in the probe (`library not found: rt`)?
- Which mold release is pinned, and how often is it updated in the rustc tree?
- Should Mach-O and other targets be excluded explicitly in the stable option?
