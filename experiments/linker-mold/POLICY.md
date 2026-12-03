# Default-linker policy and distribution analysis

Status: analysis for the mold experiment. No rustc or bootstrap change has been made. Rustc source references are to the pinned `vendor/rust` checkout (`5767825cb`, read-only). Behaviour checks used the installed nightly `1.102.0-nightly (c82ce1563 2026-11-27)`.

## Current state

- **Default on this target.** `rustc -Z unstable-options --print target-spec-json` on the installed nightly reports `linker-flavor: gnu-lld-cc` and `link-self-contained` set to the linker. So `x86_64-unknown-linux-gnu` already links with the self-contained `rust-lld` through the C driver.
- **How the default is wired.** Bootstrap's `default_linux_linker_overrides` (`src/bootstrap/src/core/config/toml/target.rs`) maps `x86_64-unknown-linux-gnu` to `SelfContainedLldCc`. `compiler/rustc_target/src/spec/base/linux_gnu.rs` turns that into `Gnu(Cc::Yes, Lld::Yes)`. Setting `rust.lld = false` disables the override.
- **What rustc passes.** `add_lld_args` (`compiler/rustc_codegen_ssa/src/back/link.rs`, around line 4131) adds `-B<sysroot>/gcc-ld` and then, for every non-wasm target, `cc_arg("-fuse-ld=lld")` (line 4182). Any mold opt-in therefore has to override this, as `ld-swap.sh` does. The driver also gets a retry path without `-fuse-ld=lld` (around line 1345) if it rejects the flag.
- **Flavor and feature selection.** `linker_and_flavor` (`link.rs`, around line 1891) takes `-C linker`/`-C linker-flavor` first, then the target spec. `adjust_flavor_to_features` applies `-C linker-features`. `LinkerFeatures` (`compiler/rustc_target/src/spec/mod.rs`, around line 779) has exactly two bits, `CC` and `LLD`. `compiler/rustc_session/src/config.rs` accepts only `+lld`/`-lld` and gates them by target; `-lld` is stable only on `x86_64-unknown-linux-gnu`. `linker_features` is untracked in `options.rs`, so changing it does not invalidate incremental caches.
- **Nothing in rustc knows about mold.** There is no mold flavor, feature, discovery step or distribution path.

## Direct `-C linker=<mold>` does not work on the default target

Checked on the installed nightly with a hello-world program (`bench/direct/`):

| Invocation | Result |
|---|---|
| `-C linker=<mold>` | fails: `mold: fatal: unknown -m argument: 64` |
| `-C linker=<mold> -C linker-features=-lld` | fails with the same `-m64` error |
| `-C linker=<mold> -C linker-flavor=ld` | fails: `library not found: rt`; GNU ld with the same flavor fails with `cannot find -lgcc_s`, so this is a driver search-path issue, not mold-specific |
| `-C linker=clang -C link-arg=-fuse-ld=<mold>` | works; prints `ok` |

The only working opt-in today is to go through a C driver with `-fuse-ld=<path>`. That is the method the benchmark and UI harness use. Users who want mold must therefore set `RUSTFLAGS` (or `.cargo/config.toml`) to something like `-C linker=clang -C link-arg=-fuse-ld=/path/to/mold`. With `-C linker=clang`, `rustc --print link-args` showed no `-fuse-ld=lld` and no `-B<sysroot>/gcc-ld`, so that link uses the system's default `ld` and not the bundled `rust-lld`. The per-project setting applies only to that project.

## Options

| Option | rustc or dist change | MCP needed? | Assessment |
|---|---|---|---|
| A. Keep `rust-lld` as default; mold opt-in via `-C linker=clang -C link-arg=-fuse-ld=...` | none | no | Works today, verified here. No new stable interface. Recommended now. |
| B. Document a recipe and offer a small wrapper script, like `ld-swap.sh` | docs only | no | Lowest-risk way to gather user reports. Wrapper must strip rustc's `-fuse-ld=lld`. |
| C. Bundle mold in the `rustc` component, selected by a new linker-feature or flavor value | new `LinkerFeatures` bit or flavor, `dist.rs` copy of the binary, bootstrap build step, stable CLI value | yes | Hermetic and consistent with `gcc-ld/`. Adds a third-party binary to every toolchain and a new stable option. |
| D. Make mold the default on `x86_64-unknown-linux-gnu` | everything in C, plus changing the bootstrap override table and `add_lld_args` | yes | Changes the default for a tier-1 target. Blocked for now by the open crash (#1741), the Mach-O status, and the performance evidence. |
| E. Discover a system `mold` at link time and use it when present | new discovery logic in rustc | yes | Not recommended. Output and behaviour would depend on the host, with no precedent for linker probing in rustc. |

## Distribution: bundled in rustup or found on the system

Bundled (`rustc` component, like `gcc-ld/`):

- Hermetic and version-matched with rustc, and works offline.
- Size: the local release builds are not stripped. Unstripped `mold` is 35.8 MB; `wild` is 16.5 MB; the bundled `rust-lld` is 11.9 MB and dynamically links a bundled `libLLVM`. Stripped sizes still need measuring before a real cost estimate.
- Licence: mold is MIT (`mold/LICENSE`, `Cargo.toml`), so redistribution is straightforward. Wild is MIT OR Apache-2.0.
- Maintenance: a new upstream tool would need its own update cadence, security response, and MSRV checks on the rustc release train.
- Dynamic dependencies of the local mold build are only `libgcc_s`, `libc` and the loader.

System-installed:

- Users control the version, and rustc adds no size.
- Hosts without mold cannot use a mold default, so a default needs a fallback. Choosing one at link time based on what is installed makes output depend on the host.
- Behaviour differences between mold releases would be visible to users without rustc being involved.

Inference: option A keeps the advantages of bundled `rust-lld` and adds mold only where a user asks. Bundling (C) makes sense only if a compiler-team decision is that mold should be a supported option; that decision is a policy question, not an engineering one.

## Recommendation

1. Now: option A, with option B as documentation. No MCP is needed for either.
2. Before any default change (D), resolve or document these blockers:
   - #1741 crash in `elf/input_files.rs`. This is reproduced at 331ac66 (see `RESULTS.md`). The upstream fix commits are not in this checkout, so the fix must be verified.
   - Mach-O status is unverified; any policy must scope itself to Linux ELF.
   - Performance: across the two benchmark runs GNU ld is slowest, Wild has the lowest median in 7 of 8 project medians, and mold beats LLD only on `fd`. The sample is four projects and the second run was under load. Needs a larger preselected workload set and independent sessions.
   - Cross-target coverage beyond x86_64 Linux and aarch64 musl.
3. If the compiler team wants a default change, write the MCP described in `MCP-draft.md`.
