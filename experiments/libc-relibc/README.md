# Experiment: Relibc as a Linux libc

## Goal

Determine whether a Rust `std` program can be linked and run against Relibc
from RedoxOS on Linux, then catalogue the ABI and API gaps. This is a long-term
compatibility investigation, not an assumption that Relibc can immediately
replace glibc or musl as rustc's Linux default.

## Status

- [ ] Pin a Relibc revision and record its build prerequisites
- [ ] Build its Linux-compatible runtime/sysroot for the host architecture
- [ ] Link and run a minimal C program against that environment
- [ ] Link a Rust `no_std` probe, then a Rust `std` program
- [ ] Run Relibc's own Linux-host test suite as a baseline
- [ ] Catalogue missing symbols and ABI/runtime incompatibilities
- [ ] Coordinate findings with Redox maintainers before considering upstream work

No Relibc checkout, build, or test run has been performed for this experiment
so far. The items below are a plan, not results.

## Investigation plan

1. Read the current upstream Relibc build instructions and confirm supported
   Linux architectures, libc APIs, and license at the pinned revision.
2. Build the documented host/Linux configuration and identify the produced
   libc, dynamic loader, crt objects, headers, and sysroot layout. Do not assume
   artifact paths from an older README remain valid.
3. Compile and run C smoke tests first. Then try a Rust `no_std` binary and a
   minimal `std` binary, recording exact compiler, target, linker, startup
   objects, and environment settings.
4. Run Relibc's documented Linux-host tests and keep their results separate
   from Rust compatibility results.
5. Track failures by category: symbol/API coverage, ABI, startup and `crt`,
   pthread behavior, TLS, unwinding, dynamic loading, and filesystem/process
   semantics.
6. Consult Redox maintainers about supported configurations and ownership
   before proposing a rustc target or a default-libc change.

## Open questions

- Can Relibc meet the C and POSIX interfaces that Rust `std` assumes on Linux?
- What are the compatibility boundaries for TLS, pthreads, unwinding, and
  `dlopen`?
- Should this be a dedicated target/environment rather than the default Linux
  libc for existing GNU or musl targets?
- How would the Relibc loader/runtime interact with linker choices such as mold?
- Would a policy-level target/default change require an MCP and compiler-team
  discussion?
