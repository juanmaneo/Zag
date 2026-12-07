# Zag

A workflow tool for Rust compiler contributors. Zag is **not** a compiler fork. It prototypes ideas for rustc out-of-tree, then prepares upstream PRs against `rust-lang/rust`.

The name is a pun on Zig, whose features inspire the first experiments.

## 1. What Zag is

Zag is a workflow tool and experiment workspace for Rust compiler contributors.
It prototypes ideas out of tree, then prepares focused patch series for upstream
`rust-lang/rust`; it is not a compiler fork.

## 2. First experiments (priority order)

1. **C passthrough**: prototype mixed C/Rust builds through Clang, inspired by `zig cc`.
2. **mold as default linker**: evaluate Linux compatibility and default-linker policy.
3. **Cross-compilation**: evaluate how to provide a target linker, C runtime, and sysroot with minimal setup.
4. **Relibc**: test Linux compatibility with the Redox OS C library.
5. **Cranelift**: evaluate `rustc_codegen_cranelift` as an optional Rust-written backend.

Current implementation and investigation status:

| Experiment | Status |
|---|---|
| [C passthrough](experiments/c-passthrough/README.md) | The `.c` / `.rs` driver supports `-o`, `-I`, and `--target=`; a separate `linker` mode forwards rustc's linker arguments unchanged to Clang. Mixed C/Rust smoke tests passed on the host and under QEMU for AArch64 musl using a Zig-backed `clang` wrapper. Cargo C compilation/archive integration and native cross-toolchain configuration remain open. |
| [mold linker](experiments/linker-mold/README.md) | mold 3.0.0 builds; four-project benchmarks were rerun (128/128 linker-only replays succeeded, output sizes matched), the x86_64 Linux stage1 linking UI suite passed (43 passed, 0 failed, 5 ignored), and LTO/sanitizer/linker-feature probes are recorded. AArch64 musl links/runs under QEMU; arm64 Mach-O link-only smoke test and mold #1741 repro are recorded. An x86_64 Linux Clang C MemorySanitizer smoke test reported the expected uninitialized read with GNU ld, LLD, mold, and Wild. AArch64 glibc, real macOS runtime, Rust MemorySanitizer, and the compiler-team policy decision remain open. |
| [Cross-compilation](experiments/cross-compilation/README.md) | Zig C and Rust `std` probes ran for AArch64 Linux musl; Cargo with a Zig linker and `cargo-zigbuild` also built and ran the probe under QEMU. A Cargo `build.rs` probe compiled an AArch64 C archive with `cc`, and the Rust test passed under QEMU. Linking that archive into Rust, proc macros, glibc runtime provisioning, a relocatable sysroot, and broader targets remain unverified. |
| [Relibc](experiments/libc-relibc/README.md) | Relibc builds on Linux; C and Rust `no_std` probes pass. A custom-target Rust `std` binary links/runs only with a measurement shim for missing ABI/runtime pieces; unshimmed link fails. Three host-test failures were investigated (one Relibc gap, one environmental, one inferred flaky race); the interactive `getpass` test could not run because `expect` was unavailable. The shared libc exports `strerror_r` but not the `__xpg_strerror_r` symbol requested by Rust `std`. |
| [Cranelift](experiments/rust-native-codegen/README.md) | Upstream backend built and configured tests passed on its pinned nightly (2026-11-30; two unsupported `stdarch` suites skipped). Probe comparisons are recorded: Cranelift compiled ripgrep faster in the measured clean release build, but its optimized workload ran about 6x slower and its binaries were larger. An x86_64 Linux panic probe caught the unwind with LLVM but not with Cranelift using either sysroot. Broader compatibility remains unmeasured. |

## 3. Facts to rely on (verified Nov 2026)

- mold (`github.com/rui314/mold`) is now **written in Rust**. It builds with Cargo, needs Rust 1.95+, and still needs a C compiler present to build.
- It supports ELF. An arm64 Mach-O link-only smoke test passed; macOS runtime behavior and broader Mach-O support remain unverified.
- Its README benchmarks (Aug 2026, maintainer-run) claim about 4.9x faster than LLD and 1.9x faster than Wild at the median. **Re-run these yourself before citing them in a PR.**
- Wild now lives at `github.com/wild-linker/wild`. It fails to link several large programs in mold's benchmarks, so it is the less complete option.
- MIT license, so bundling mold is fine.
- rustc already ships `rust-lld` and uses it by default on some targets. Read that history and the `-C linker-features` flag before proposing a new default.
- LLVM stays C++. Swapping the linker removes one non-Rust tool, not all of them.
- Cross-compilation pain in Rust is mostly **linker, libc and sysroot**, not the compiler. `cargo-zigbuild` already exploits Zig's bundled toolchain.
- Relibc (`gitlab.redox-os.org/redox-os/relibc`, GitHub mirror `redox-os/relibc`) is a portable C standard library **written in Rust**, MIT licensed. Verified from its README (Nov 2026):
  - Supports **Redox OS and Linux**; architectures: i586, x86_64, aarch64, riscv64gc.
  - Ships its own dynamic loader (`src/ld_so`) and crt runtime (`crt0`, `crti`, `crtn`) — a full replacement stack, not just a libc.a.
  - Generates C headers with `cbindgen`; builds with `make all` (needs `cbindgen` and `expect` installed).
  - Tests run on a Linux host via `./check.sh --test --host` — usable as our compatibility smoke test.
  - Caveat: it is "under heavy development" and mainly designed for Redox; Linux support goes through the `sc` crate. Glibc API coverage is partial, so "default libc for Linux" is a long-horizon goal, not a quick PR.

## 4. Decisions made

- **Prototype in Rust, not OCaml.** An OCaml prototype cannot reuse HIR, MIR or `TyCtxt`, so every idea would be written twice. Use:
  - an out-of-tree driver with `#![feature(rustc_private)]` (like Clippy and Miri)
  - `a-mir-formality` for type-system ideas
  - Miri for semantics ideas
- OCaml is optional, for language-design sketches only. If used, it is a tool dependency, **not** a submodule.
- Rust upstream is a **shallow, blobless submodule** at `vendor/rust`.
- Pin a nightly per experiment, since `rustc_private` drivers break on nightly bumps.

## 5. Repo layout

```
zag/
├── Cargo.toml                # workspace
├── README.md
├── .cargo/config.toml        # `cargo xtask` alias
├── rust-toolchain.toml       # pinned nightly for the workspace
├── crates/
│   ├── zag-cli/              # `zag` binary (logic in lib.rs, thin main.rs)
│   ├── zag-driver/           # rustc_private driver (logic in lib.rs)
│   └── zag-proto/            # shared helpers
├── experiments/
│   ├── c-passthrough/
│   ├── linker-mold/
│   ├── cross-compilation/
│   ├── libc-relibc/
│   └── rust-native-codegen/
├── xtask/                    # build/CI tasks: coverage, ci, clean
├── vendor/
│   └── rust/                 # submodule: rust-lang/rust
└── patches/                  # per-experiment format-patch series
```

## 6. Setup commands

```sh
git init zag && cd zag
git submodule add --depth 1 https://github.com/rust-lang/rust vendor/rust
git submodule update --init --depth 1 --filter=blob:none
cargo new --lib crates/zag-proto
cargo new crates/zag-cli
cargo new --lib crates/zag-driver
```

Then create a workspace `Cargo.toml` listing the three crates.

Build config for the compiler (`vendor/rust/bootstrap.toml`; older checkouts call it `config.toml`):

```toml
[llvm]
download-ci-llvm = true

[rust]
incremental = true
```

Build stage 1 with `./x.py build library` (or `./x build` on newer checkouts). Expect a long first build.

## 7. `zag` CLI commands

| Command | Purpose |
|---|---|
| `zag sync` | Update the submodule to upstream and rebase experiment branches |
| `zag new <idea>` | Create an experiment dir, driver skeleton and submodule branch |
| `zag build` | Run bootstrap with the tuned config |
| `zag test <rustc-test-path>` | Run the selected rustc test path, then `tidy` and `fmt --check` |
| `zag pr` | Bless tests, squash, generate PR description (and MCP text if needed) |

`sync`, `new`, `build`, and `test` are implemented. `pr` remains planned. These commands shell out to git and rustc's `x` / `x.py`; they do not reimplement those tools. For example, `zag test tests/ui/linking` validates the path is contained in `vendor/rust`, then runs that test path, `x.py test tidy`, and `x.py fmt --check`.

## 8. Experiment results and next steps

### C passthrough

The driver (`cargo run -p zag-driver -- [-o OUT] [-I DIR]... [--target=TRIPLE] inputs...`)
compiles `.c` and `.rs` inputs to `zag-N.o` objects in a private staging
directory and links them through Clang. It forwards `-I DIR` and `-IDIR` in
order to Clang for C compilation only. It rejects unknown options and refuses
to overwrite existing outputs. A static mixed C/Rust AArch64 musl executable
ran under QEMU using a Zig-backed `clang` wrapper. The separate `linker`
subcommand forwards rustc's linker arguments unchanged to Clang; Cargo C
compilation/archive integration and native cross-toolchain configuration
remain open.
See the [experiment notes](experiments/c-passthrough/README.md).

### mold

On x86_64 Linux, the corrected linker shim passed the stage1 linking UI suite
(43 passed, 0 failed, 5 ignored). Four-project benchmarks and linker-feature
probes are recorded in the [experiment notes](experiments/linker-mold/README.md),
along with an AArch64 musl QEMU smoke test, a link-only Mach-O probe, and a
mold #1741 reproduction. On x86_64 Linux, Clang C binaries linked by GNU ld,
LLD, mold, and Wild all produced the expected MemorySanitizer diagnostic.
Rust MemorySanitizer remains untested. The policy analysis and MCP draft are not a compiler-team
decision; the draft is not ready to file.

### Cross-compilation

The Zig C cross-link succeeded, and a static Rust `std` binary for AArch64
Linux musl ran under QEMU. Disabling rustc's self-contained link inputs avoided
duplicate startup symbols from rustc and Zig. Cargo workflows using a Zig linker
and `cargo-zigbuild` also ran under QEMU. A separate `build.rs` ran on the x86_64
host and used `cc` with a target-specific Zig wrapper to build an AArch64 C
archive. The Rust integration test passed under QEMU, but nothing calls the C
code, so its use in the binary is unverified. Proc macros, a relocatable sysroot, the glibc runtime, and
other targets remain unverified; see the
[probe record](experiments/cross-compilation/README.md).

### Relibc

The Linux runtime built and ran a C `printf` test and a minimal Rust `no_std`
probe. Rebuilt `std` for a custom target links and runs only with a measurement
shim; the unshimmed link fails. Three host-test failures were investigated,
and the interactive `getpass` test was blocked by missing `expect`.
`check-exports.sh` confirmed that shared `libc.so` exports `strerror_r` but
not `__xpg_strerror_r`; the check does not establish behavioral equivalence.
See the
[experiment notes](experiments/libc-relibc/README.md) for the ABI gaps and caveats.

### Cranelift

The upstream backend and its sysroot built on its pinned nightly, and the
configured tests passed with two unsupported `stdarch` suites skipped. LLVM
comparisons cover compile time, runtime and binary size on a limited, noisy
probe set. In one unoptimized x86_64 Linux run, LLVM caught the panic with
`catch_unwind`. Cranelift aborted (exit 134) with its own sysroot and exited 101
with the LLVM sysroot; the panic message printed but was not caught in either
case. The strategy in effect was not independently established. Broader feature
and target coverage remain open. Zag's default backend is unchanged. See the [experiment notes](experiments/rust-native-codegen/README.md).

## 9. Process notes for upstream

- Large or policy-level changes need an **MCP (Major Change Proposal)** or compiler-team discussion before a PR. Changing a default linker almost certainly qualifies.
- Run `tidy`, `rustfmt` and the relevant UI tests before pushing.
- Bless UI test output deliberately, and review the diff.

### Git policy for this repo

- **Always commit** work as it lands; keep the tree clean.
- **Never push.** Pushing `zag` itself — and pushing branches to a rustc fork to open upstream PRs — is a deliberate human action, never an agent step.

## 10. Open questions

- Is mold's Mach-O support good enough for macOS targets?
- Does mold handle every linker flag rustc passes (check `-C linker-features`, version scripts, `--gc-sections` interactions)?
- How should rustc distribute mold: bundled in rustup components, or found on the system?
- C passthrough: shell out to clang or link against libclang?
- Relibc: can it satisfy everything `std` assumes on Linux (TLS, unwinding, pthread semantics, dlopen)? Its own ld.so would also interact with the mold experiment (different `DT_NEEDED`/interp layout than glibc's).

## 11. Working in Zed

- Open the repo root. rust-analyzer needs rustc sources: `rustup component add rustc-dev llvm-tools` on the pinned nightly.
- Add a `rust-toolchain.toml` per experiment to pin the nightly.
- For `vendor/rust`, use its own `rust-analyzer` setup (`./x.py setup` offers an editor config).
- `.zed/tasks.json` provides **zag build** and **zag test: rustc linking UI** tasks. They invoke the workspace CLI with `cargo run -p zag-cli -- ...`; the test task runs `tests/ui/linking`, then rustc tidy and formatting checks. Select them from Zed's task picker.

## 12. Coverage and CI (xtask)

Build/CI tasks live in the `xtask` crate (the xtask pattern: no Makefiles, no
bash). Run via the cargo alias:

- `cargo xtask coverage` — runs `cargo-llvm-cov --workspace --all-targets` with
  zero uncovered lines, regions and functions in reported files. It excludes
  every `src/main.rs`; files absent from the report are not independently checked.
  Separate Cargo workspaces
  under `experiments/` (for example the cross-compilation and Relibc probes) are
  not measured by this gate.
- `cargo xtask ci` — `cargo fmt --check`, `cargo clippy -D warnings`, then
  coverage. This is the gate every change must pass.
- `cargo xtask clean` — `cargo clean` for the root workspace, then
  `cargo clean --target-dir` for each experiment cache. A cache is a directory
  named `target` that contains `CACHEDIR.TAG`, so source modules such as
  `src/target` are kept. Discovery runs under `experiments/` first, so nothing
  is deleted if it fails. Symlinks are not followed, and unreadable entries are
  skipped silently. Run it from the repository root; the paths are relative to
  the working directory. `vendor/rust` build output is not covered.

Conventions that make the thresholds reachable:

- Application logic lives in `lib.rs`; `src/main.rs` files are excluded from
  coverage (`--ignore-filename-regex=src/main\.rs$`).
- Error paths are tested for real: read-only dirs for `fs` errors, fake `./x`
  scripts for bootstrap outcomes, a bogus program name for spawn failures, and
  throwaway git repos (with local-path submodules) for `sync`/`new`.
- `cargo-llvm-cov` is installed automatically if missing. The driver's
  permission-based cleanup tests use `setpriv` to run unprivileged when invoked
  as root.
