# Experiment: cross-compilation

## Goal

Make cross-compilation usable with minimal manual setup by treating the target
linker, C runtime, and sysroot as one coherent toolchain. Zig is a useful
reference because `zig cc` can provide target-aware compiler and linker support;
this is not a claim that rustc itself needs to be replaced.

## Status

- [x] Verify a Zig C cross-link probe for AArch64 Linux musl
- [x] Cross-compile a Rust `std` program and run it under QEMU
- [x] Verify a Cargo workflow for `aarch64-unknown-linux-musl` (Zig linker, QEMU runner)
- [x] Compare Zig's sysroot/linker behavior with `cargo-zigbuild` (musl only)
- [x] Record reproducible setup, target coverage, and observed failure mode
- [x] Document what Zig bundles for musl and glibc targets
- [ ] Provide and test a glibc runtime (`ld-linux-aarch64.so.1`, `libc.so.6`) for `*-linux-gnu` targets
- [ ] Determine whether rustc needs target metadata changes or Cargo/toolchain packaging only

## Verified probes

The following was verified on the development host:

- Zig `0.17.1` compiled `probe.c` for `aarch64-linux-musl`.
- Rust `1.102.0-nightly (c82ce1563 2026-11-27)` compiled the Rust `std` probe
  for `aarch64-unknown-linux-musl`, using Zig as its linker.
- The Rust output was a statically linked AArch64 ELF and ran successfully
  under `/usr/bin/qemu-aarch64`.
- A Cargo project (`cargo-probe/`) built and ran for the same target, both with
  a manual Zig linker and with `cargo-zigbuild` (see below).

This demonstrates working cross-link paths for AArch64 musl when the matching
Rust target standard library, Zig, and QEMU are installed. It does **not**
demonstrate a relocatable sysroot, glibc targets, broad target coverage, or
building Rust `std` for targets other than the one above.

### Zig C probe

From the repository root:

```sh
zig cc -target aarch64-linux-musl \
  experiments/cross-compilation/probe.c -o /tmp/zag-c-cross-probe
file /tmp/zag-c-cross-probe
readelf -h /tmp/zag-c-cross-probe
```

### Rust `std` probe

The installed Rust targets included `aarch64-unknown-linux-musl` and
`x86_64-unknown-linux-gnu`. From the repository root:

```sh
rustc --target aarch64-unknown-linux-musl \
  -C link-self-contained=no \
  -C linker=experiments/cross-compilation/zig-aarch64-linux-musl-linker.sh \
  experiments/cross-compilation/probe.rs \
  -o /tmp/zag-rust-cross-probe
file /tmp/zag-rust-cross-probe
readelf -l /tmp/zag-rust-cross-probe
/usr/bin/qemu-aarch64 /tmp/zag-rust-cross-probe
```

The program prints `zag cross-compilation probe`. The linker wrapper invokes
`zig cc -target aarch64-linux-musl` with rustc's linker arguments.

### Failure mode and workaround

The first Rust link attempt without `-C link-self-contained=no` failed because
Rust's self-contained musl startup objects and Zig's musl sysroot both supplied
startup entry points (`_start` and `_start_c`). Disabling Rust's self-contained
link inputs let Zig provide the target CRT and libc, and the resulting binary
linked and ran under QEMU. This is a verified workaround for this setup, not a
recommendation to disable self-contained linking for other targets.

## Cargo workflow (verified, `aarch64-unknown-linux-musl`)

Probe layout (all under this directory):

| Path | Role |
|---|---|
| `cargo-probe/Cargo.toml` | Package with an empty `[workspace]`, so Cargo does not attach it to the Zag workspace |
| `cargo-probe/src/main.rs` | Prints `zag cargo cross-compilation probe` |
| `cargo-probe/.cargo/config.toml` | Sets the default target, Zig linker, `link-self-contained=no`, and the QEMU runner |
| `zig-aarch64-linux-musl-linker.sh` | `exec zig cc -target aarch64-linux-musl "$@"` (shared with the direct rustc probe) |

`cargo-probe/.cargo/config.toml`:

```toml
[build]
target = "aarch64-unknown-linux-musl"

[target.aarch64-unknown-linux-musl]
# Relative to the directory that contains this .cargo/ directory.
linker = "../zig-aarch64-linux-musl-linker.sh"
rustflags = ["-C", "link-self-contained=no"]
runner = "qemu-aarch64"
```

From `experiments/cross-compilation/cargo-probe`:

```sh
cargo build     # produces target/aarch64-unknown-linux-musl/debug/zag-cargo-cross-probe
cargo run       # runs it under qemu-aarch64 via the runner setting
```

What was needed, and what was checked:

- Cargo resolves the relative `linker` path against the directory containing
  `.cargo/`. The `-v` output showed it as an absolute path through `..`.
- The root `rust-toolchain.toml` (`channel = "nightly"`) applies to the probe
  and selects the nightly that already has the musl standard library.
- Without `link-self-contained=no` the link fails with the same
  `duplicate symbol: _start` / `_start_c` error as the direct rustc probe
  (negative control, `RUSTFLAGS=""`).
- Without the Zig linker the link fails: host `cc` rejects
  `-mfix-cortex-a53-843419` (negative control,
  `CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER=cc`).
- `cargo run` printed the probe line under QEMU.

Build scripts and proc macros still compile for the host with the host
toolchain. `cargo-probe` has none; see the build-script probe below.

### Build-script probe (verified, `aarch64-unknown-linux-musl`)

`cargo-buildrs-probe/` has a `build.rs` using the `cc` crate (`cc 1.12.0`
resolved) to compile `probe_lib.c`, and writes `$OUT_DIR/info.txt` with
`HOST`, `TARGET`, `CARGO_CFG_TARGET_ARCH`. `src/main.rs` prints it;
`tests/cross.rs` checks it under the QEMU runner. No `unsafe`, no FFI.

```sh
cd experiments/cross-compilation/cargo-buildrs-probe
cargo run --offline    # needs cc in the registry cache, else drop --offline
cargo test --offline
find target/aarch64-unknown-linux-musl -name libprobe_lib.a -exec readelf -h {} \;
```

Observed output under `qemu-aarch64`:

```
build script info: host=x86_64-unknown-linux-gnu target=aarch64-unknown-linux-musl target_arch=aarch64
rust arch: aarch64
```

The build script ran on the x86_64 host; `cargo test` ran the test on the
target via the runner. `probe_lib.o` extracted from `libprobe_lib.a` is an
AArch64 ELF relocatable.

Required config (`.cargo/config.toml`, beyond `cargo-probe`'s):

```toml
[env]
CC_aarch64_unknown_linux_musl = { value = "../zig-cc-aarch64-linux-musl.sh", relative = true }
AR_aarch64_unknown_linux_musl = "ar"
```

Limitations and failure modes seen:

- Overriding `CC_aarch64_unknown_linux_musl=cc` selected the host compiler;
  linking failed with `ld.lld: ... is incompatible with aarch64linux`. The
  behavior with no target-specific compiler configured was not tested.
- Pointing `CC_<target>` at `zig-aarch64-linux-musl-linker.sh` fails: `cc`
  appends `--target=aarch64-unknown-linux-musl`, and Zig rejects it with
  `unable to parse target query ... UnknownOperatingSystem`. The fix is
  `zig-cc-aarch64-linux-musl.sh`, which drops `--target=*` and pins
  `-target aarch64-linux-musl`. Not tested: `cc` versions other than 1.12.0.
- Host `ar` successfully created the archive containing the AArch64 object.
  `zig ar` was not tried.
- `cc` emits `cargo:rustc-link-lib=static=probe_lib` and a
  `cargo:rustc-link-search` directive for the archive's output directory.
  This requests native linkage; it is not evidence that an archive member
  was included in the executable. No Rust code references the C function,
  and the QEMU test verifies build-script metadata, not C execution.
- Proc macros were not tested.
- `cargo zigbuild --offline` also built this probe with the existing config
  and `cargo-zigbuild 0.24.1`. This does not establish which C compiler
  wrapper it selected. The separately run `cargo test --offline` uses ordinary
  Cargo, not `cargo-zigbuild`.

### `cargo-zigbuild` (verified, musl only)

Installed with network access (crates.io index and crate downloads for its
dependency tree; no other host was needed for the install). The install root
and target dir were kept under this experiment:

```sh
cargo install cargo-zigbuild --locked \
  --root experiments/cross-compilation/.tools/cargo-zigbuild \
  --target-dir experiments/cross-compilation/.tools/cargo-zigbuild-target
```

Result: `cargo-zigbuild 0.24.1` installed in about 17 seconds. Its wrapper cache
went to `~/.cache/cargo-zigbuild/` and Zig's global cache to `~/.cache/zig/`,
both outside the repository.

Usage from `cargo-probe/`:

```sh
PATH=$PWD/../.tools/cargo-zigbuild/bin:$PATH cargo zigbuild
```

- With the existing `.cargo/config.toml`, `cargo-zigbuild` sets the linker
  through its own environment variable, which overrides the config `linker`.
  The config `rustflags` and `runner` still apply. The probe ran under QEMU.
- With `RUSTFLAGS=""` (no `link-self-contained=no`), the build also linked and
  ran under QEMU. `ZIG_VERBOSE_LINK=1` showed only Zig's own `crt1.o` and
  `libc.a` on the link line.
- Reason (read from the `cargo-zigbuild 0.24.1` source,
  `src/zig/linker_args.rs`): for musl targets it drops any `.o` argument that
  contains both `self-contained` and `crt`, and drops `-lc`. So it removes
  rustc's startup objects instead of asking rustc to omit them. This is the
  source-level explanation of the observed behavior; the drop-list was not
  otherwise tested.

Not evaluated with `cargo-zigbuild`: glibc targets (no `rust-std` for
`*-linux-gnu` is installed, see below), `cargo test` with a runner, other
architectures.

## Sysroot provisioning

Zig `0.17.1` is at `/usr/bin/zig`. `zig env` reports `lib_dir = /usr/lib/zig`.

### What Zig bundles (verified by inspection)

| Path | Size | Contents |
|---|---|---|
| `/usr/lib/zig/libc/musl` | 10 MB | musl sources: `crt/`, `src/`, `arch/`, `ldso/`, `include/`. No prebuilt `libc.a` or `crt1.o`. |
| `/usr/lib/zig/libc/glibc` | 1.7 MB | glibc `csu/`, `sysdeps/`, `misc/` and similar sources, plus `abilists` ABI tables. No glibc runtime. |
| `/usr/lib/zig/libc/include` | 142 MB | Headers per target, including `aarch64-linux-musl` and `aarch64-linux-gnu`. |

For musl, Zig builds `crt1.o`, `libc.a`, and `libcompiler_rt.a` on demand into
its global cache. Verified with an empty cache (`ZIG_GLOBAL_CACHE_DIR` set to a
directory under `.tools/`): the first musl C build took about 37 seconds and
produced an 82 MB cache. The resulting binary ran under QEMU.

For glibc, Zig generates link-time stubs into its cache. The generated
`libc.so.6` is about 246 KB, and its function symbols have size 0. It is an ABI
stub, not a runtime. Verified results:

- `zig cc -target aarch64-linux-gnu.2.38 -static` fails with
  `libc of the specified target requires dynamic linking`.
- The dynamic build links against `libc.so.6` with interpreter
  `/lib/ld-linux-aarch64.so.1`. Running it under `qemu-aarch64` fails with
  `Could not open '/lib/ld-linux-aarch64.so.1'` (exit 255).
- The host has no AArch64 glibc (`/usr/aarch64-linux-gnu` and
  `/usr/lib/aarch64-linux-gnu` do not exist).

### What rustup provides

`~/.rustup/toolchains/nightly-x86_64-unknown-linux-gnu/lib/rustlib/aarch64-unknown-linux-musl/lib/self-contained/`
holds `crt1.o`, `rcrt1.o`, `Scrt1.o`, `crti.o`, `crtn.o`, `crtbegin*.o`,
`crtend*.o`, `libc.a` (6.5 MB), and `libunwind.a`. This is a second musl libc,
separate from Zig's. The `-C link-self-contained=no` workaround avoids mixing
the two. Using rustup's `libc.a` with Zig as the linker only is inference and
was not tested.

`rustup target list --installed` shows only `aarch64-unknown-linux-musl` and
`x86_64-unknown-linux-gnu` for the nightly. No `aarch64-unknown-linux-gnu`
standard library is present. Adding it would need a `rustup target add`
download, which was not done in this experiment.

### Per-target view

| Target | Zig C link | Rust `std` installed | Runtime to run it | Verified |
|---|---|---|---|---|
| `aarch64-unknown-linux-musl` | Yes. libc built on demand. | Yes (rustup) | `qemu-aarch64` | C, Rust `std` (rustc), Cargo (manual linker), Cargo (`cargo-zigbuild`) |
| `aarch64-linux-gnu` (glibc) | Dynamic only. Link-time stubs. | No | Needs a glibc sysroot with `ld-linux-aarch64.so.1` and `libc.so.6`. Not provided. | C dynamic link only; run fails |
| Other musl and glibc targets | Headers and sources are bundled. | Not checked | Not checked | Not tested |

What a zero-configuration setup would need, from these results (inference
where noted):

- musl: `zig` on `PATH`, the rustup `rust-std` component for the target, and a
  runner (QEMU) for execution. `cargo-zigbuild` removes the need for
  `link-self-contained=no` here. The first build pays the one-time libc build
  cost, which is about 37 seconds and 82 MB in a fresh cache.
- glibc (inference): a sysroot with the target's glibc runtime and
  `ld-linux` at the expected path, plus `rust-std` for the glibc triple. Zig
  does not supply the runtime. Whether Zig can use a distro-provided sysroot
  passed through `--sysroot` was not tested.

## QEMU

Final run, `cargo-probe/`:

| Workflow | Command | Result |
|---|---|---|
| Cargo + Zig linker | `cargo run` | Probe line printed under `qemu-aarch64` |
| `cargo-zigbuild` | `cargo zigbuild` | Probe line printed; binary is AArch64 `EXEC`, statically linked |
| `cargo-zigbuild`, no `RUSTFLAGS` | `RUSTFLAGS="" cargo zigbuild` | Probe line printed; binary is AArch64 `EXEC` |

Also rerun: the C probe built with a fresh Zig cache ran under QEMU. The glibc
binaries described above did not run.

Versions: rustc and cargo `1.102.0-nightly` (`c82ce1563`, `ae8f06eb4`),
`zig 0.17.1`, `cargo-zigbuild 0.24.1`, `qemu-aarch64 11.1.3`.

## Reproduction

From the repository root:

```sh
# Direct rustc + Zig (verified earlier)
rustc --target aarch64-unknown-linux-musl -C link-self-contained=no \
  -C linker=experiments/cross-compilation/zig-aarch64-linux-musl-linker.sh \
  experiments/cross-compilation/probe.rs -o /tmp/zag-rust-cross-probe
/usr/bin/qemu-aarch64 /tmp/zag-rust-cross-probe

# Cargo + Zig linker
cd experiments/cross-compilation/cargo-probe && cargo run

# cargo-zigbuild (install once, then build)
cargo install cargo-zigbuild --locked \
  --root experiments/cross-compilation/.tools/cargo-zigbuild \
  --target-dir experiments/cross-compilation/.tools/cargo-zigbuild-target
PATH=$PWD/experiments/cross-compilation/.tools/cargo-zigbuild/bin:$PATH \
  cargo zigbuild --manifest-path experiments/cross-compilation/cargo-probe/Cargo.toml
```

Generated files are ignored by `experiments/cross-compilation/.gitignore`:
`cargo-probe/target/`, `cargo-probe/Cargo.lock`, `out/`, `.tools/`,
`downloads/`, and `*.log`.

## Next probes

- Provide a glibc runtime for `aarch64-linux-gnu` (distro sysroot or a
  prebuilt one) and run a dynamic binary under `qemu-aarch64 -L <sysroot>`.
  This needs `rustup target add aarch64-unknown-linux-gnu` for the Rust side.
- Identify which C compiler wrapper `cargo-zigbuild` selects for the build-script probe.
- Link C code from a build script into the Rust binary (needs approval for
  `unsafe` FFI), and test proc macros.
- Repeat the musl probe for one more architecture (for example `x86_64` or
  `riscv64`) to check that the workaround is not AArch64-specific.
- Decide whether rustc should omit its self-contained musl startup objects when
  an external linker is configured. This is a rustc question, not settled here.

## Open questions

- Which parts should be supplied by rustup, Zig, Cargo, or the host OS?
- Can one toolchain provide a sufficiently compatible libc and sysroot across
  target triples and libc variants? For glibc, Zig does not ship a runtime.
- How should this experiment interact with mold and the Relibc experiment?
- Is the main upstream change in rustc target specifications, or is this better
  solved entirely in external tooling? The `link-self-contained` default on
  musl is the one rustc-side behavior that interacted with the Zig linker here.
