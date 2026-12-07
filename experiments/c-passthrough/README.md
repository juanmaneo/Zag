# Experiment: C passthrough

## Goal

Accept C translation units alongside Rust source in the Zag driver, similar to
`zig cc`, and determine the smallest useful compiler-driver interface that
could inform an upstream rustc proposal.

## Status

- [x] Initial `.c` / `.rs` file-argument prototype in `crates/zag-driver`
- [x] Compile C with Clang and Rust source to object files, then link through Clang
- [x] Mixed C/Rust executable smoke test on the host (`drive_links_c_main_with_rust_module_and_runs_it`)
- [x] Minimal command-line options: `-o <path>` and `--target=<triple>`
- [x] Output naming and overwrite safety (default name, `zag-N.o` objects, refuse existing files)
- [x] Test target flag forwarding with stub compilers
- [x] Multiple-translation-unit test: three C files linked and run (`drive_links_three_c_translation_units_and_runs_them`)
- [x] Clear messages for failed compiles, failed links, unknown options, unsupported inputs, and missing tools
- [x] Ordered C header search directories via `-I <dir>` and `-I<dir>`
- [ ] Broader option model (compiler/linker flag splitting, `-l`, `-L`, etc.)
- [x] Add a linker mode that forwards rustc's linker arguments to Clang unchanged
- [ ] Integrate C compilation/archive output with Cargo dependency and build-script handling (see [Cargo integration](#cargo-integration))
- [x] Mixed C/Rust AArch64 musl smoke test under QEMU with a Zig-backed `clang` wrapper
- [ ] Archive output and driver-native cross-toolchain configuration
- [ ] Decide whether to shell out to Clang or use a library interface

## Current prototype

Run the driver with source paths, for example:

```sh
cargo run -p zag-driver -- -o app path/to/main.c path/to/module.rs
```

For linker-wrapper use, invoke `zag-driver linker` followed by the arguments
rustc would pass to its configured linker. The subcommand forwards every
argument, including non-UTF-8 arguments, to Clang without parsing or rewriting:

```sh
#!/bin/sh
exec /path/to/zag-driver linker "$@"
```

Point Cargo's target `linker` setting at that wrapper. It provides the linker
handoff only; the wrapper does not compile C sources or create archives for a
Cargo `build.rs`.

Source-mode flags (anything else starting with `-` is rejected as an unknown option):

- `-o <path>`: executable path. Defaults to the first input with its extension
  removed (in the input's directory). A missing value is an error.
- `-I <dir>` or `-I<dir>`: add a non-empty header search directory. May be
  repeated; directories are passed in order to Clang for C compilation only,
  not to rustc or the linker. A missing or empty directory is an error.
  `-I` consumes the next argument verbatim, so `-I -o` treats `-o` as the directory.
- `--target=<triple>`: must be non-empty. Passed to Clang as `--target=<triple>`
  (compile and link) and to rustc as `--target <triple>`.

Non-option arguments are inputs; only `.c` and `.rs` are accepted, and at least
one is required. C files are compiled with `clang -c`; Rust files with
`rustc --crate-type=lib --emit=obj`. rustc runs with its default edition
(2015); there is no `--edition` option.

Objects (`zag-<index>.o`) and the linked executable are produced in a private
(`0700`) staging directory named `.zag-stage-<pid>-<output file name>`, created
next to the output. Same-basename inputs therefore do not collide, and existing
files are never touched. A leftover staging directory with the same name is an
error; it is never reused. The executable is published with a hard link, which
fails atomically instead of overwriting. The staging directory is removed on
success and on failure. If removing it fails after publishing, the driver
returns a cleanup error and the complete executable stays at the destination.

On success the driver prints `linked <path>` and exits 0. On failure it prints
`zag-driver: <error>` and exits 1.

Errors are the typed `DriveError`; I/O errors keep their `source()` and tool
failures keep their `ExitStatus`.

Safety checks run before any tool is invoked: all input extensions are
validated, and the driver refuses to proceed if the output path already exists
(including symlinks, dangling symlinks, and hard links to inputs) or cannot be
inspected.

A mixed program should provide `main` in C and expose Rust functions using the
C ABI.

## Diagnostics

Real output from this host (clang 23.1.5, GNU ld; paths shortened):

```text
$ zag-driver bad.c                 # bad.c: `return 0` without a semicolon
bad.c:1:26: error: expected ';' after return statement
...
zag-driver: clang failed to compile bad.c: exit status: 1

$ zag-driver undef.c               # undef.c calls an undefined function
/usr/bin/ld: .zag-stage-<pid>-undef/zag-0.o: in function `main':
undef.c:(.text+0x10): undefined reference to `missing_fn'
clang: error: linker command failed with exit code 1 (use -v to see invocation)
zag-driver: clang linker failed: exit status: 1

$ zag-driver ok.c notes.txt
zag-driver: unsupported input extension: notes.txt

$ zag-driver obj.o
zag-driver: unsupported input extension: obj.o

$ zag-driver -m64 ok.c
zag-driver: unknown option: -m64

$ PATH=/nonexistent zag-driver ok.c
zag-driver: failed to run clang: No such file or directory (os error 2)
```

After each failure above, the output path and staging directory were absent.
The link failure does not name the object in the driver's own message; the
linker's line above it does.

## Limitations

This is deliberately not a complete `zig cc` implementation. There is no `-c`
mode, no general flag passthrough, no `-l` or `-L`, no library search
model, no archive handling, and no compatibility promise. `clang` and `rustc`
are found on `PATH` in normal use.

### Cargo integration

Partially unblocked. The `linker` subcommand forwards rustc's linker arguments
to Clang unchanged. Cargo invokes a configured linker without a subcommand, so
select it through a small wrapper script that runs `zag-driver linker "$@"`.

This supports Cargo's final-link handoff, but does not yet provide a C compiler
interface to `build.rs`: the source driver writes only executables and removes
its temporary objects. A build script still needs to compile C and produce an
archive itself before Cargo can link it. The wrapper also assumes Clang accepts
the linker arguments rustc emits for the selected target/toolchain.

### Archives and cross-linking

There is no archive (`ar`) output or driver option for a target sysroot or
linker. The following smoke test supplies the C toolchain through `PATH`.

### AArch64 musl smoke test

Verified on x86_64 Linux with Clang 23.1.5, rustc
`1.102.0-nightly (c82ce1563 2026-11-27)`, Zig 0.17.1, and QEMU 11.1.3.
Install the target for the active Rust toolchain with
`rustup target add aarch64-unknown-linux-musl` if needed. From the repo root,
with `zig`, `qemu-aarch64`, `file`, and `readelf` on `PATH`:

```sh
set -eu
cargo build -p zag-driver
work=$(mktemp -d)
mkdir "$work/bin"
cat > "$work/main.c" <<'EOF'
#include <stdio.h>
extern int rust_answer(void);
int main(void) {
    int n = rust_answer();
    printf("answer=%d\n", n);
    return n != 42;
}
EOF
cat > "$work/answer.rs" <<'EOF'
#[no_mangle]
pub extern "C" fn rust_answer() -> i32 { 42 }
EOF
cat > "$work/bin/clang" <<'EOF'
#!/bin/sh
set -eu
if [ "${1-}" != '--target=aarch64-unknown-linux-musl' ]; then
    echo 'unexpected target argument' >&2
    exit 1
fi
shift
exec zig cc -target aarch64-linux-musl "$@"
EOF
chmod +x "$work/bin/clang"
PATH="$work/bin:$PATH" target/debug/zag-driver \
    --target=aarch64-unknown-linux-musl -o "$work/app" \
    "$work/main.c" "$work/answer.rs"
file "$work/app"
readelf -h "$work/app"
qemu-aarch64 "$work/app"
```

The driver exited 0 and printed `linked <path>`. `file` reported a statically
linked 64-bit AArch64 ELF; `readelf` reported `EXEC` and `AArch64`. QEMU
printed `answer=42` and exited 0, confirming the call from C into Rust.

Without the `PATH` override (use a fresh output path), the host Clang exited 1
while compiling C: it picked up `/usr/include/bits/floatn.h`, which reported
`__float128 is not supported on this target`. Passing the Rust triple directly
to `zig cc` also failed (`UnknownOperatingSystem`). The wrapper translates only
the leading target flag and preserves the other arguments. Unlike the
[standalone Rust `std` probe](../cross-compilation/README.md#rust-std-probe),
rustc here emits only an object: Zig supplies the C runtime and performs the
final link. This does not validate Rust `std` linkage through the driver,
Cargo integration, or other targets.

## Tests and validation

- Behavior is covered by stub-toolchain tests: fake `clang` and `rustc`
  scripts record their arguments and fail on request. Stub tests take a lock
  so that a freshly written script is never exec'd while another test's
  write descriptor is still open (ETXTBSY).
- Host smoke tests run real Clang and rustc. They cover a mixed C/Rust
  executable and three C translation units.
- Permission-based tests (cleanup after publishing, using a read-only staging
  directory) are root-sensitive. Root can remove files from a `555` directory,
  so that test fails under root. Run the test suite as a normal user.
- `cargo xtask ci` requires 100% line, region, and function coverage for
  `zag-driver`.

## Next steps

1. Add static-library/archive output and input handling, then verify that a
   Cargo `build.rs`-produced C archive is linked and called from Rust.
2. Add target toolchain and sysroot configuration so the AArch64 musl smoke
   test can run without a `PATH` wrapper.
4. Compare the maintenance and distribution costs of shelling out to Clang with
   using `libclang`; do not assume the latter is preferable.
5. Revisit whether this belongs in rustc or in a companion driver once the
   prototype demonstrates a user-facing benefit.
