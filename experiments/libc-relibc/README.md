# Experiment: Relibc as a Linux libc

## Goal

Determine whether Rust `std` can link and run against Relibc (Redox's Rust libc)
on Linux, and catalogue the ABI/API gaps. Long-term investigation, not a claim
that Relibc can replace glibc/musl.

## Status (2026-12-03)

- [x] Relibc built for `x86_64-unknown-linux-gnu`; C `printf` test passes.
- [x] `no_std` probe links and runs.
- [x] Rust `std` rebuilt with `-Zbuild-std` for a custom target
  (`targets/x86_64-unknown-linux-relibc.json`). **Links and runs only with a
  measurement shim** (`shims/relibc_std_shim.c`); without it, the link fails.
- [x] Host tests: three failures, all investigated (below).
- [ ] `expect`-driven tests: **not run**, `expect` is not installed (`tclsh` is).
  Needs `expect` on the host; not installed without approval.
- [ ] Coordinate with Redox maintainers before any upstream work.

## Pinned inputs

- Relibc `fb9c8eb0a7d1cccffa6ba0e541f08e0113091e3a` (GitHub mirror), cloned into
  the git-ignored `relibc-src/` (`.gitignore`: `relibc-src/`, `out/`). Relibc pins
  `nightly-2026-05-24`.
- Std build used the repo-root toolchain (`channel = "nightly"`, unpinned;
  `1.102.0-nightly c82ce1563 2026-11-27` with `rust-src`). It differs from
  Relibc's pin and worked anyway.
- `cbindgen` 0.29.4 was installed with cargo into `out/tools` (local, not a
  system install).
- Build: `make all TARGET=x86_64-unknown-linux-gnu CC=x86_64-linux-gnu-gcc LD=ld AR=ar NM=nm OBJCOPY=objcopy`.
  Tests: same overrides with `test` / `test-once TESTBIN=...`.
- Harness workaround: `[workspace]` appended to the ignored
  `relibc-src/tests/Cargo.toml` (the clone sits inside the Zag tree). Not an
  upstream change.
- Sysroot: `relibc-src/sysroot/x86_64-unknown-linux-gnu/` (`lib/crt0.o`,
  `ld64.so.1`, `libc.so`, `libc.a`, `include/`). `libdl/libpthread/librt` are
  empty stubs; no `libm.so`.

## Scripts and layout

- `scripts/relibc-cc.sh SRC.c OUT [flags]`: compile a C file against the sysroot.
- `scripts/relibc-linker.sh`: cargo linker (gcc, `-nostartfiles`, Relibc `crt0.o`,
  Relibc dynamic linker, rpath). `RELIBC_LINK_STAGE` = `raw` (default),
  `static-unwind` (`-lgcc_s` -> static `libgcc_eh`+`libgcc`), `shim`
  (static-unwind + `out/shim/relibc_std_shim.o` + `--wrap=pthread_getattr_np`).
  Compile the shim to `out/shim/relibc_std_shim.o` first.
- `hello-std/`: probe crate (own workspace); bins `args threads tls unwind fs dlopen`.
  ```sh
  cd hello-std
  RELIBC_LINK_STAGE=shim cargo build --bins -Zbuild-std=std -Zjson-target-spec \
    --target ../targets/x86_64-unknown-linux-relibc.json --target-dir ../out/target-std
  ```
- Pitfall: cargo does not track `RELIBC_LINK_STAGE` or shim changes. Delete
  `debug/build/hello-std`, `debug/hello-std*`, `debug/incremental/hello_std-*`
  under the target dir before relinking.
- gdb pitfall: gdb attributes symbols in Relibc's libc using the host glibc file.
  Use `/proc/<pid>/maps` for ownership.
- Logs are in `out/` (ignored).

## Target spec

`x86_64-unknown-linux-relibc.json`: llvm-target `x86_64-unknown-linux-gnu`, os
`linux`, env `gnu`, `gnu-cc` flavor, `panic-strategy unwind`, dynamic linking,
thread-local, tier 3. It reuses Linux `std` unchanged (the `cfg(target_os =
"linux")` code), so every Linux libc assumption applies to Relibc.

## Std link results

| Stage | Result |
|---|---|
| `raw` | core/alloc/std/panic_unwind compile. Link fails: `mmap64`, `open64`, `__xpg_strerror_r`, `lseek64`, `fstat64`, `stat64` undefined. Host `libgcc_s.so.1` also drags ~30 glibc-versioned refs (`pthread_*@GLIBC_2.34`, `memcpy@GLIBC_2.14`, `_dl_find_object@GLIBC_2.35`, ...). |
| `static-unwind` | Only the six names above plus `_dl_find_object` remain. |
| `shim` | Links. |

### Shim contents (measurement only, not a fix)

- `open64`, `fstat64`, `stat64`, `lseek64`, `mmap64` forward to the plain names;
  `__xpg_strerror_r` -> `strerror_r`.
- `__wrap_pthread_getattr_np`: Relibc returns base NULL/size 0 for the main
  thread on Linux (`src/pthread/mod.rs:31-47`, TODO). std's
  `install_main_guard_linux` then underflows and aborts (exit 132). The wrap
  reads `[stack]` from `/proc/self/maps` and `RLIMIT_STACK`.
- `pthread_setname_np`: no-op (Relibc lacks it; std calls it for named threads).
- `_dl_find_object`: implemented over `dl_iterate_phdr` (glibc layout, PT_LOAD
  extent + PT_GNU_EH_FRAME). Host libgcc_eh needs it; a `-1` stub made
  `_Unwind_Find_FDE` return NULL and every panic abort.

### Runtime probes (shim stage), all PASS

`hello-std` (prints, exit 0), `args`, `threads` (spawn/join, `Builder::name`;
OS thread name not set), `tls` (`thread_local!` isolation), `unwind`
(`catch_unwind` + panic in spawned thread; needs `_dl_find_object`), `fs`
(create/metadata/seek/read), `dlopen` (Relibc-linked plugin via `dlopen`/`dlsym`).
Do not `dlopen` host libs such as `libm.so.6` (resolves to host glibc, crashes).

ABI check `probes/layout-check.c` (relibc vs glibc, x86_64): identical for
`off_t`, `ino_t`, `mode_t`, `struct stat` size and the probed field offsets,
`dl_phdr_info`, `Elf64_Phdr`. This supports the LFS forwarders only for those
fields.

### Reproduce the `__xpg_strerror_r` export gap

From this experiment directory, run `sh scripts/check-exports.sh` against the
installed sysroot. At Relibc revision
`fb9c8eb0a7d1cccffa6ba0e541f08e0113091e3a`, the relevant output was:

```text
MISSING __xpg_strerror_r
PRESENT strerror_r
```

This confirms why the shim supplies a separate symbol: the shared libc exports
`strerror_r`, not the name Rust `std` requests. This check measures symbol
availability, not whether the two functions behave identically.

The sysroot was rebuilt with `cbindgen` 0.29.4 from `out/tools/bin` on `PATH`
(`make -C relibc-src sysroot/x86_64-unknown-linux-gnu` with the same `TARGET`,
`CC`, `LD`, `AR`, `NM`, `OBJCOPY` overrides). A plain `make test` fails at
the sysroot step when `cbindgen` is not on `PATH`.

## Host tests

`unistd/getpass` is the only interactive test in `EXPECT_INPUT_NAMES`.
With the prebuilt host test in place, run this from the experiment directory:

```sh
getpass=relibc-src/tests/build_x86_64-unknown-linux-gnu/bins_expect_input/unistd/getpass
expect "$getpass.exp" "$getpass" test args
```

The invocation exited 127 (`expect: command not found`) before launching the
binary. `make test-once` is not equivalent: its recipe uses the ordinary test
verifier, not the Expect driver.

`make ... test`: **three** failures (`out/host-test-full.log`):

1. **`signals/stackoverflow`: real Relibc gap.** `MINSIGSTKSZ=2048`/`SIGSTKSZ=8096`
   are hardcoded (`src/header/signal/constants.rs:138`); `sysconf(_SC_MINSIGSTKSZ)`
   and `_SC_SIGSTKSZ` return -1 (`unistd/sysconf/linux.rs:326-327`). This host
   reports `AT_MINSIGSTKSZ=3376` (glibc: 3376 / 13504). With a 2048-byte
   altstack the SIGSEGV handler frame cannot be built: strace shows a second
   SIGSEGV with `si_code=SI_KERNEL`, exit 139. Same test with 3376 or 8192
   passes. Fix: derive from `AT_MINSIGSTKSZ` (glibc >= 2.34 behaviour; from
   memory). A glibc variant also crashed at 3376, but because the handler calls
   `printf` (test-design artifact), not sysconf.
2. **`netdb/netdb`: environmental for Relibc.** A line-tagged copy shows one
   failing check under Relibc: `getnetbyname("link-local")` returns NULL
   because this host has no `/etc/networks` (the same check fails under glibc).
   glibc additionally fails the empty-name `h_errno` check (cause not
   verified). Side divergence: Relibc `gethostname(NULL, 0)` returns 0 with no
   `ENAMETOOLONG` (`unistd/mod.rs:620-641`); not the cause of the exit status.
3. **`signals/pthread_kill-self`: flaky test race, not a Relibc defect
   (inference).** 10/100 runs failed (run was cut by timeout at ~98). The
   failing line is `pthread_kill-self.c:72` (`handler_called == -1`); the
   printed "Try again (11)" / "Success (0)" is stale `errno` from the macro, not
   a `pthread_kill` error. After `sem_post(&sem_thread)` the thread can set
   `handler_called=-1` before main polls it. My `os_tid`-publish hypothesis was
   refuted: the child writes `os_tid` before unlocking the creation mutex that
   `pthread_create` waits on (`pthread/mod.rs:213,248`). Not run against glibc.

## Std assumptions that break

- **pthread:** main-thread stack bounds unset (shim); no `pthread_setname_np`
  (shim no-op). Create/join work.
- **TLS:** `thread_local!` works per thread. `__cxa_thread_atexit_impl` exists
  but was not tested.
- **Unwinding:** Relibc exports no `_Unwind_*`; std needs the host's static
  `libgcc_eh`, built for glibc, which calls `_dl_find_object` (glibc >= 2.35).
  Shimmed. Inference: a `libgcc_eh` built for a non-glibc target would use
  `dl_iterate_phdr` and need no shim (not built or tested).
- **dlopen:** works for Relibc-linked libraries with absolute paths; the loader
  special-cases `libc.so.6`.
- **libc ABI:** LFS64 aliases and `__xpg_strerror_r` missing (shimmed).

## Upstreamability (inference)

A target spec alone cannot work: Relibc needs `pthread_setname_np`,
`_dl_find_object` (or a matching libgcc_eh), LFS64 aliases, `__xpg_strerror_r`,
main-thread stack bounds, and `AT_MINSIGSTKSZ`-based constants. Rustc would also
need a Relibc-specific `target_env`/base spec (the Redox spec uses `base::redox`
and is not reusable). Needs Redox and compiler-team discussion; no upstream
attempt was made.

## Open items

- Upstream Relibc fixes for the gaps above; rerun without the shim.
- Build `libgcc_eh` for a non-glibc target and retest unwinding.
- Run the `expect` tests once `expect` is installed.
- Root `README.md` sections 2 and 8 still say the std link fails and two host
  tests fail; update them (outside this experiment's scope).
