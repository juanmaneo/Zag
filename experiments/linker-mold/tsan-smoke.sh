#!/bin/sh
# ThreadSanitizer smoke test for GNU ld, LLD, mold, and Wild.
#
# TSan needs std instrumented with -Zsanitizer=thread, so this builds with
# cargo -Zbuild-std rather than plain rustc (feature-smoke.sh covers ASan with
# the prebuilt std). The linker is chosen by the ld-swap.sh shim through ZAG_LD,
# which cargo does not track, so the instrumented std is built once and only
# the leaf crate is relinked for each linker.
#
# Usage: sh experiments/linker-mold/tsan-smoke.sh
# CSV results are written to results/tsan-smoke.csv; logs go under the ignored
# bench/tsan directory. Exits non-zero if any actual status differs from the
# pinned expectation.
set -u

ROOT=$(git rev-parse --show-toplevel)
EXP="$ROOT/experiments/linker-mold"
T="$EXP/bench/tsan"
CSV="$EXP/results/tsan-smoke.csv"
TARGET=x86_64-unknown-linux-gnu
mismatches=0
mkdir -p "$T/src"
: > "$CSV"
echo "linker,expected,status,bytes,detail" >> "$CSV"

cat > "$T/Cargo.toml" <<'TOML'
[package]
name = "zag-tsan"
version = "0.0.0"
edition = "2021"

[workspace]
TOML

# The race is intentional: two threads write the same u64 without
# synchronization. TSan must report it.
cat > "$T/src/main.rs" <<'RS'
use std::thread;

struct Shared(*mut u64);
unsafe impl Send for Shared {}
unsafe impl Sync for Shared {}

fn main() {
    let mut value = Box::new(0u64);
    let shared = std::sync::Arc::new(Shared(&mut *value));
    let handles: Vec<_> = (0..2)
        .map(|_| {
            let s = shared.clone();
            thread::spawn(move || unsafe {
                for _ in 0..1000 {
                    std::ptr::write_volatile(s.0, std::ptr::read_volatile(s.0) + 1);
                }
            })
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }
    println!("{}", *value);
}
RS

export RUSTFLAGS="-Zsanitizer=thread"
export CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER="$EXP/ld-swap.sh"

for linker in ld lld mold wild; do
  case $linker in
    ld) path=ld ;;
    lld) path=lld ;;
    mold) path="$EXP/mold/target/release/mold" ;;
    wild) path="$EXP/wild/target/release/wild" ;;
  esac
  export ZAG_LD="$path"

  record() {
    echo "$linker,PASS,$1,$2,$3" >> "$CSV"
    [ "$1" = PASS ] || mismatches=$((mismatches + 1))
  }

  touch "$T/src/main.rs"
  if ! (cd "$T" && cargo build -Zbuild-std=std,panic_abort --target "$TARGET" \
    --target-dir "$T/target") > "$T/build-$linker.log" 2>&1; then
    record BUILD_FAIL 0 "see bench/tsan/build-$linker.log"
    echo "BUILD_FAIL $linker"
    continue
  fi

  bin="$T/target/$TARGET/debug/zag-tsan"
  cp "$bin" "$T/zag-tsan-$linker"
  bytes=$(stat -c%s "$T/zag-tsan-$linker")
  "$T/zag-tsan-$linker" > "$T/run-$linker.log" 2>&1
  rc=$?
  if [ "$rc" -eq 66 ] && grep -q "ThreadSanitizer: data race" "$T/run-$linker.log"; then
    record PASS "$bytes" race_detected
  else
    record RUN_FAIL "$bytes" "exit=$rc"
  fi
  echo "$linker: exit=$rc status=$(tail -n 1 "$CSV" | cut -d, -f3)"
done

echo "Results: $CSV"
if [ "$mismatches" -ne 0 ]; then
  echo "$mismatches result(s) differ from pinned expectations" >&2
  exit 1
fi
