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
- [ ] Broader option model (compiler/linker flag splitting, `-I`, `-l`, `-L`, etc.)
- [ ] Integrate with Cargo and dependency/build-script handling (blocked; see [Cargo integration](#cargo-integration))
- [ ] Archives and cross-linking (blocked; see [Archives and cross-linking](#archives-and-cross-linking))
- [ ] Decide whether to shell out to Clang or use a library interface

## Current prototype

Run the driver with source paths, for example:

```sh
cargo run -p zag-driver -- -o app path/to/main.c path/to/module.rs
```

Flags (anything else starting with `-` is rejected as an unknown option):

- `-o <path>`: executable path. Defaults to the first input with its extension
  removed (in the input's directory). A missing value is an error.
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
mode, no flag passthrough, no `-I`, `-l`, or `-L`, no header or library search
model, no archive handling, and no compatibility promise. `clang` and `rustc`
are found on `PATH` in normal use.

### Cargo integration

Blocked. The driver cannot sit between Cargo and rustc:

- rustc invokes its linker with flags such as `-m64`, `-Wl,--as-needed`, and
  `-lgcc_s`. `rustc --print link-args` for a hello-world binary lists 22
  dash-prefixed arguments on this host. The driver rejects every unknown
  dash-prefixed argument, so it cannot be used as `linker = ...` in
  `.cargo/config.toml`.
- The driver only writes executables. It has no compile-only or archive mode
  and deletes its objects, so a `build.rs` has nothing to pass to
  `cargo:rustc-link-lib=static=...`. A build script could call Clang itself,
  but that bypasses the driver.

Unblocking this needs a linker-mode CLI that accepts rustc's linker arguments
and an output mode that keeps objects or archives. Neither exists.

### Archives and cross-linking

Blocked. There is no archive (`ar`) output. `--target` is forwarded to Clang and
rustc and is covered only by stub-toolchain tests. No cross-target compile or
link has been run through this driver. The cross-compilation experiment's Zig
results do not cover this path.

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

1. Specify a linker-mode CLI that accepts rustc's linker arguments. Decide how
   compiler and linker flags are split.
2. Add headers and static libraries (`-I`, `.a` inputs) and check them with
   real Clang.
3. Make target and sysroot selection compose with the cross-compilation
   experiment, then verify one cross-link through this driver.
4. Compare the maintenance and distribution costs of shelling out to Clang with
   using `libclang`; do not assume the latter is preferable.
5. Revisit whether this belongs in rustc or in a companion driver once the
   prototype demonstrates a user-facing benefit.
