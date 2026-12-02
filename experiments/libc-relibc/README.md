# Experiment: Relibc as a Linux libc

## Goal

Determine whether Rust programs can link and run against Relibc from RedoxOS on
Linux, then catalogue the ABI and API gaps. This is a long-term compatibility
investigation, not an assumption that Relibc can immediately replace glibc or
musl as rustc's Linux default.

## Status (2026-12-02)

- [x] Pin Relibc revision and record its build prerequisites.
- [x] Build the Linux runtime/sysroot for `x86_64-unknown-linux-gnu`.
- [x] Compile and run Relibc's C `stdio/printf` test on the Linux host.
- [x] Link and run a minimal Rust `no_std` probe against Relibc.
- [x] Attempt to link a Rust `std` program; it fails at link time with missing
  Linux ABI symbols and host-toolchain/glibc dependencies.
- [x] Run the main Relibc Linux-host test set; two tests failed (details below).
- [x] Record initial link and runtime gaps.
- [ ] Install `expect` and complete the expect-driven portion of the host test
  suite.
- [ ] Investigate the two failing host tests and extend the ABI/runtime audit.
- [ ] Coordinate findings with Redox maintainers before considering upstream
  work.

**Current conclusion:** the build, a C test, and a deliberately small Rust
`no_std` program work with Relibc's Linux runtime. A normal Rust `std` program
built for `x86_64-unknown-linux-gnu` does not link against it. This is evidence
for further investigation, not evidence that Relibc can replace the libc for
existing Linux targets.

## Pinned inputs and prerequisites

- Relibc mirror revision: `fb9c8eb0a7d1cccffa6ba0e541f08e0113091e3a`.
- Relibc toolchain: `nightly-2026-05-24` with `rust-src` (Rust
  `1.98.0-nightly`, commit `23a3312d9`, dated 2026-05-23).
- Target: `x86_64-unknown-linux-gnu`.
- Submodules were initialized recursively at the revisions present in the
  pinned Relibc checkout.
- Build prerequisites used here: Cargo, `rust-src`, `cbindgen` 0.29.4, GNU
  compiler/binutils, and `make`. Relibc's test runner also uses `expect`; it
  was not installed in this environment.

The Relibc README describes Linux support through the `sc` crate, says the
project is mainly designed for Redox and under heavy development, and lists
`i586`, `x86_64`, `aarch64`, and `riscv64gc` architectures. The repository
contains its own loader and crt runtime in addition to the C library.

## Reproducing the build and C tests

From the Relibc checkout, put `cbindgen` on `PATH` and build the host target.
This environment needed explicit tool names because the Makefile's default
prefixed `x86_64-linux-gnu-ar` (and related tools) were not installed:

```sh
make all TARGET=x86_64-unknown-linux-gnu \
  CC=x86_64-linux-gnu-gcc LD=ld AR=ar NM=nm OBJCOPY=objcopy
```

The successful build produced these artifacts under
`target/x86_64-unknown-linux-gnu/`:

- `release/libc.a` and `release/libc.so`
- `release/ld_so.o`
- `release/crt0.o`, `release/crti.o`, and `release/crtn.o`
- generated headers under `include/`

Installing the test sysroot and running the focused C test:

```sh
make -j 16 TARGET=x86_64-unknown-linux-gnu \
  CC=x86_64-linux-gnu-gcc LD=ld AR=ar NM=nm OBJCOPY=objcopy \
  test-once TESTBIN=bins_dynamic/stdio/printf
```

**Result:** passed. The Relibc `stdio/printf` C test ran successfully with the
installed Relibc loader and libraries.

The documented `./check.sh --test --host` command was also attempted, but its
Makefile configuration selected the unavailable `x86_64-linux-gnu-ar` before
running tests. Direct `make` with command-line tool overrides worked around
that. Because this checkout lives under Zag's ignored `target/` directory, an
empty `[workspace]` section was temporarily added to the ignored checkout's
`tests/Cargo.toml` to keep Cargo from associating the excluded test crate with
Zag's workspace. This is a local test-harness workaround; it is not an upstream
Relibc change.

## Relibc host test results

The main host test set was run with:

```sh
make -j 16 TARGET=x86_64-unknown-linux-gnu \
  CC=x86_64-linux-gnu-gcc LD=ld AR=ar NM=nm OBJCOPY=objcopy test
```

The test runner reported two failures:

- `signals/stackoverflow`: process terminated with `SIGSEGV`.
- `netdb/netdb`: exited with status 1.

The other cases in the main test runner did not report failures. The runner also
logged slow executions for some alarm/sleep tests. The expect-driven test phase
was not reached after the main test set failed, and `expect` is not installed,
so the documented full suite is not yet complete. These results are a baseline,
not a clean pass.

## Rust probes

Probe sources are in [`probes/`](probes/). Use the installed sysroot path for
`RELIBC_SYSROOT` in the following commands.

### `no_std`

The probe defines its own `_start`, calls Relibc's `puts`, then exits with a
Linux syscall. It avoids glibc startup objects and Rust `std`:

```sh
rustc +nightly-2026-05-24 experiments/libc-relibc/probes/no_std.rs \
  --edition=2024 -o target/relibc-no-std \
  -L native="$RELIBC_SYSROOT/lib" \
  -C link-arg="-Wl,--dynamic-linker=$RELIBC_SYSROOT/lib/ld64.so.1" \
  -C link-arg="-Wl,-rpath,$RELIBC_SYSROOT/lib" \
  -C link-arg=-nostartfiles \
  -C link-arg=-fuse-ld=bfd -C panic=abort
./target/relibc-no-std
```

**Result:** linked and ran, printing `hello from Rust no_std`. The host
rustc's default LLD rejected references to init-array boundary symbols from
Relibc's shared library; appending `-fuse-ld=bfd` selected GNU BFD and allowed
this probe to link.

### `std`

The `std` probe is a normal `println!` program. Pointing the GNU target at the
Relibc sysroot and loader does not suffice:

```sh
rustc +nightly-2026-05-24 experiments/libc-relibc/probes/std.rs \
  --edition=2024 -o target/relibc-std \
  -L native="$RELIBC_SYSROOT/lib" \
  -C link-arg="-Wl,--dynamic-linker=$RELIBC_SYSROOT/lib/ld64.so.1" \
  -C link-arg="-Wl,-rpath,$RELIBC_SYSROOT/lib" \
  -C link-arg=-fuse-ld=bfd -C panic=abort
```

**Result:** link failed. The host Rust `std` objects reference symbols not
provided by the selected Relibc library, including `open64`, `fstat64`,
`lseek64`, `stat64`, `mmap64`, and `__xpg_strerror_r`. The host GCC startup
object also requires `__libc_start_main`. In addition, the host
`libgcc_s.so.1` brought versioned glibc dependencies such as
`pthread_getspecific@GLIBC_2.34`, `memcpy@GLIBC_2.14`, and `_dl_find_object@GLIBC_2.35`.
The initial LLD attempt additionally rejected Relibc's init-array boundary
references; using BFD removes that linker-specific error but not the missing
ABI/runtime dependencies.

This probe uses the prebuilt host `std` for the GNU target; it does **not**
test a `std` rebuilt for a dedicated Relibc target. A custom target spec and a
Relibc-compatible Rust runtime/toolchain would be a separate, substantial
piece of work.

## Initial gaps and remaining work

1. Investigate the `signals/stackoverflow` and `netdb/netdb` failures; rerun
   focused cases and separate Relibc defects from host/environment constraints.
2. Install `expect` in a suitable test environment and complete the tests that
   use it.
3. Define a target/sysroot integration, then rebuild Rust `std` against it.
   Audit startup, symbol aliases, TLS, pthread behavior, unwinding, dynamic
   loading, and process/filesystem semantics rather than treating the current
   link errors as a complete inventory.
4. Ask Redox maintainers which Linux configurations are supported and where
   they want compatibility work. Coordinate before proposing a rustc target or
   default-libc change.
5. Decide whether a dedicated target/environment is appropriate. Replacing
   libc for existing GNU or musl targets would be a policy-level change and
   would likely need an MCP and compiler-team discussion.
