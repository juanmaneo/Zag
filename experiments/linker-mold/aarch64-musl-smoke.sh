#!/bin/sh
# Link a static aarch64 musl Rust binary with ld.lld, mold, and Wild, then run
# each under qemu-user. This is a cross-architecture ELF smoke test, not a
# full mold test-suite run.
#
# Requires: rustup target aarch64-unknown-linux-musl, clang, qemu-aarch64, and
# the mold/wild release binaries built under this experiment. Outputs go to the
# gitignored bench/aarch64-musl/ directory.
set -u

EXP=$(cd "$(dirname "$0")" && pwd)
OUT="$EXP/bench/aarch64-musl"
mkdir -p "$OUT"
cd "$OUT" || exit 2

command -v qemu-aarch64 >/dev/null 2>&1 || { echo "qemu-aarch64 is required" >&2; exit 2; }
printf '%s\n' 'fn main() { let v: Vec<u64> = (1..=10).collect(); println!("sum={}", v.iter().sum::<u64>()); }' > hello.rs

status=0
for ld in "$(command -v ld.lld)" "$EXP/mold/target/release/mold" "$EXP/wild/target/release/wild"; do
  n=$(basename "$ld")
  rm -f "hello-$n"
  if ! rustc --edition 2021 --target aarch64-unknown-linux-musl \
      -C linker=clang -C link-arg=--target=aarch64-linux-musl \
      -C link-arg=-fuse-ld="$ld" -C link-arg=-static \
      hello.rs -o "hello-$n" 2> "err-$n.log"; then
    echo "$n: link FAILED (see bench/aarch64-musl/err-$n.log)"
    status=1
    continue
  fi
  echo "$n: $(llvm-readelf -h "hello-$n" | sed -n 's/^ *Machine: *//p')"
  echo "  comment: $(strings "hello-$n" | grep -m1 -E '^mold |Linker: ' | head -n 1)"
  if out=$(timeout 20 qemu-aarch64 "./hello-$n" 2>&1); then
    echo "  qemu run: $out"
  else
    echo "  qemu run FAILED: $out"
    status=1
  fi
done
exit $status
