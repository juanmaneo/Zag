# Zag

A workflow tool for Rust compiler contributors. Zag is **not** a compiler fork. It prototypes ideas for rustc out-of-tree, then prepares upstream PRs against `rust-lang/rust`.

The name is a pun on Zig, whose features inspire the first experiments.

## 1. What Zag is

Zag is a workflow tool and experiment workspace for Rust compiler contributors.
It prototypes ideas out of tree, then prepares focused patch series for upstream
`rust-lang/rust`; it is not a compiler fork.

## 2. First experiments (priority order)

1. **mold as default linker** (start here). Smallest PR, no compiler redesign needed.
2. **C passthrough**: accept `.c` files in the driver and hand them to clang, like `zig cc`.
3. **Cross-compilation as a first-class feature**: bundled linker plus sysroot per target, zero configuration.
4. **Rust-native codegen** (later): look at `rustc_codegen_cranelift` as the answer to "LLVM is C++".
5. **Relibc as libc** (from RedoxOS): prototype using Relibc as the default libc. Much bigger lift than the linker swap; see facts below.

Current implementation and investigation status:

| Experiment | Status |
|---|---|
| [mold linker](experiments/linker-mold/README.md) | Linux x86_64 compatibility, benchmark, and linker-feature probes are recorded; policy and broader platform coverage remain open. |
| [C passthrough](experiments/c-passthrough/README.md) | Initial `.c` / `.rs` driver prototype and host mixed-link smoke test are implemented; Cargo integration is not. |
| [Cross-compilation](experiments/cross-compilation/README.md) | Zig AArch64 Linux musl C probe verified; Rust cross-linking remains unverified. |
| [Rust-native codegen](experiments/rust-native-codegen/README.md) | Cranelift evaluation plan only; no build or benchmark has been run. |
| [Relibc](experiments/libc-relibc/README.md) | Investigation scaffold only; no checkout, build, or compatibility test has been run. |

## 3. Facts to rely on (verified Nov 2026)

- mold (`github.com/rui314/mold`) is now **written in Rust**. It builds with Cargo, needs Rust 1.95+, and still needs a C compiler present to build.
- It supports ELF and has a `macho` directory. **Mach-O maturity is unchecked.**
- Its README benchmarks (Aug 2026, maintainer-run) claim about 4.9x faster than LLD and 1.9x faster than Wild at the median. **Re-run these yourself before citing them in a PR.**
- Wild now lives at `github.com/wild-linker/wild`. It fails to link several large programs in mold's benchmarks, so it is the less complete option.
- MIT license, so bundling mold is fine.
- rustc already ships `rust-lld` and uses it by default on some targets. Read that history and the `-Zlinker-features` flag before proposing a new default.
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
│   └── linker-mold/          # first experiment
├── xtask/                    # build/CI tasks: coverage, ci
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

## 8. Experiment plans

### First task: `experiments/linker-mold`

Goal: show whether mold can be the default Linux linker without regressions.

1. Build mold: `cargo build --release` in a mold checkout.
2. Manual baseline in a test project's `.cargo/config.toml`:
   ```toml
   [target.'cfg(target_os = "linux")']
   linker = "clang"
   rustflags = ["-C", "link-arg=-fuse-ld=/abs/path/to/mold"]
   ```
3. Benchmark harness: link 3 to 5 real Rust projects with LLD, mold and Wild. Record wall time, failures and output size.
4. Run the rustc UI tests that involve linking with mold as the linker and note failures.
5. Read the existing `rust-lld` default and `-Zlinker-features` flag in `compiler/rustc_codegen_ssa` before touching rustc.
6. Write up results. Decide whether an MCP is needed.

### C passthrough: `experiments/c-passthrough`

The existing driver accepts `.c` and `.rs` source paths, compiles them to
objects, and links through Clang. Its limits and next steps are in the
[experiment notes](experiments/c-passthrough/README.md); this is not yet Cargo
integration or a complete `zig cc` replacement.

### Cross-compilation: `experiments/cross-compilation`

A Zig C cross-link probe produced an AArch64 Linux musl ELF, but Rust cross-
compilation has not yet been verified. See the
[probe record and plan](experiments/cross-compilation/README.md).

### Rust-native codegen: `experiments/rust-native-codegen`

The Cranelift evaluation is not started; the
[experiment notes](experiments/rust-native-codegen/README.md) define the test
matrix and prerequisites without claiming results.

### Later task: `experiments/libc-relibc`

Goal: link a Rust std binary against Relibc on Linux and catalogue the gaps.

1. Build Relibc for `x86_64-unknown-linux-gnu` on the host (`make all`), producing a sysroot with its `ld.so` and crt objects.
2. Define a custom target spec (JSON target or `-Zbuild-std` with a patched spec) pointing at the Relibc sysroot: linker flavor, pre/post-link objects, and `libc` linkage.
3. Link a hello-world `std` binary; record every missing symbol and ABI mismatch.
4. Run Relibc's own test suite on the host (`./check.sh --test --host`) as the compatibility baseline.
5. Write up: which std assumptions break (pthread, TLS, unwinding, `dlopen`), and whether a `tier-X`-style target spec could ever be upstreamed. Almost certainly needs an MCP plus t-compiler/t-lang discussion; coordinate with the Redox team, who already maintain a `x86_64-unknown-redox` target in rustc.

## 9. Process notes for upstream

- Large or policy-level changes need an **MCP (Major Change Proposal)** or compiler-team discussion before a PR. Changing a default linker almost certainly qualifies.
- Run `tidy`, `rustfmt` and the relevant UI tests before pushing.
- Bless UI test output deliberately, and review the diff.

### Git policy for this repo

- **Always commit** work as it lands; keep the tree clean.
- **Never push.** Pushing `zag` itself — and pushing branches to a rustc fork to open upstream PRs — is a deliberate human action, never an agent step.

## 10. Open questions

- Is mold's Mach-O support good enough for macOS targets?
- Does mold handle every linker flag rustc passes (check `-Zlinker-features`, version scripts, `--gc-sections` interactions)?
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

- `cargo xtask coverage` — runs `cargo-llvm-cov` and **fails unless coverage is
  100% for files, lines, regions and functions**.
- `cargo xtask ci` — `cargo fmt --check`, `cargo clippy -D warnings`, then
  coverage. This is the gate every change must pass.

Conventions that make 100% reachable:

- All logic lives in `lib.rs`; every `src/main.rs` is a thin wrapper and is
  excluded from coverage (`--ignore-filename-regex=src/main\.rs$`).
- Error paths are tested for real: read-only dirs for `fs` errors, fake `./x`
  scripts for bootstrap outcomes, a bogus program name for spawn failures, and
  throwaway git repos (with local-path submodules) for `sync`/`new`.
- `cargo-llvm-cov` is installed automatically on first `cargo xtask coverage`.
