#!/bin/sh
# Exercise rustc linker features with GNU ld, LLD, mold, and Wild.
#
# Usage: sh experiments/linker-mold/feature-smoke.sh
# CSV results are written to results/feature-smoke.csv; compiler/linker logs
# are written under the ignored bench/feature-smoke directory. Each row has a
# pinned `expected` status; the script exits non-zero if any actual `status`
# differs, so documented limitations are recorded rather than forced to PASS.
set -u

ROOT=$(git rev-parse --show-toplevel)
EXP="$ROOT/experiments/linker-mold"
WORK="$EXP/bench/feature-smoke"
CSV="$EXP/results/feature-smoke.csv"
RUSTC=${ZAG_RUSTC:-rustc}
PLUGIN=${ZAG_LLVMGOLD:-/usr/lib/LLVMgold.so}
[ -f "$PLUGIN" ] || { echo "missing LLVM linker plugin: $PLUGIN (set ZAG_LLVMGOLD)" >&2; exit 2; }
mkdir -p "$WORK"
: > "$CSV"
echo "linker,feature,expected,status,bytes,detail" >> "$CSV"
mismatches=0

cat > "$WORK/main.rs" <<'RS'
#[no_mangle]
pub extern "C" fn zag_exported() -> i32 {
    40 + helper()
}

#[no_mangle]
pub extern "C" fn zag_hidden() -> i32 {
    helper()
}

#[inline(never)]
fn helper() -> i32 {
    2
}

fn main() {
    assert_eq!(zag_exported(), 42);
    assert_eq!(zag_hidden(), 2);
}
RS

cat > "$WORK/exports.map" <<'MAP'
ZAG_1 {
  global: zag_exported;
  local: *;
};
MAP

cat > "$WORK/asan.rs" <<'RS'
fn main() {
    let mut data = Box::new([0u8; 8]);
    unsafe {
        std::ptr::write_volatile(data.as_mut_ptr().add(9), 42);
    }
}
RS

# Pinned expectations. plugin-lto-auto is rustc's default linker-plugin LTO
# `-C linker-plugin-lto` without a path): it passes -plugin-opt but no
# `-plugin`, so only LLD, which reads LLVM bitcode natively, links it. Explicit
# plugin paths and clang -flto (which adds -plugin) should work for every linker.
expected() {
  case "$1/$2" in
    ld/plugin-lto-auto | mold/plugin-lto-auto | wild/plugin-lto-auto) echo LINK_FAIL ;;
    *) echo PASS ;;
  esac
}

for linker in ld lld mold wild; do
  case $linker in
    ld) path=ld ;;
    lld) path=lld ;;
    mold) path="$EXP/mold/target/release/mold" ;;
    wild) path="$EXP/wild/target/release/wild" ;;
  esac

  for feature in dynamic lto static gc-sections version-script asan plugin-lto plugin-lto-auto plugin-lto-clang; do
    output="$WORK/$linker-$feature"
    log="$WORK/$linker-$feature.log"
    expect=$(expected "$linker" "$feature")
    flags=""
    source="$WORK/main.rs"
    case $feature in
      dynamic) ;;
      lto) flags="-C lto=fat -C codegen-units=1" ;;
      static) flags="-C target-feature=+crt-static" ;;
      gc-sections) flags="-C link-arg=-Wl,--gc-sections" ;;
      version-script) flags="-C link-arg=-Wl,--export-dynamic -C link-arg=-Wl,--version-script=$WORK/exports.map" ;;
      asan)
        flags="-Z sanitizer=address -C debuginfo=1"
        source="$WORK/asan.rs"
        ;;
      plugin-lto) flags="-C linker-plugin-lto=$PLUGIN -C lto=thin -C codegen-units=1" ;;
      plugin-lto-auto) flags="-C linker-plugin-lto -C lto=thin -C codegen-units=1" ;;
      plugin-lto-clang) flags="-C linker-plugin-lto -C lto=thin -C codegen-units=1 -C link-arg=-flto" ;;
    esac

    record() {
      echo "$linker,$feature,$expect,$1,$2,$3" >> "$CSV"
      [ "$1" = "$expect" ] || mismatches=$((mismatches + 1))
    }

    if ! "$RUSTC" "$source" -o "$output" --edition=2021 \
      -C linker=clang -C "link-arg=-fuse-ld=$path" $flags > "$log" 2>&1; then
      record LINK_FAIL 0 "see bench/feature-smoke/$linker-$feature.log"
      echo "LINK_FAIL $linker/$feature (expected $expect)"
      continue
    fi

    bytes=$(stat -c%s "$output")
    detail=ok
    status=PASS
    if [ "$feature" = version-script ]; then
      if ! nm -D --defined-only "$output" | grep -q zag_exported; then
        status=ASSERT_FAIL
        detail=zag_exported_not_dynamic
      elif nm -D --defined-only "$output" | grep -q zag_hidden; then
        status=ASSERT_FAIL
        detail=zag_hidden_was_exported
      fi
    elif [ "$feature" = static ]; then
      if readelf -l "$output" | grep -q INTERP; then
        status=ASSERT_FAIL
        detail=static_binary_has_interp
      fi
    elif [ "$feature" = dynamic ]; then
      if ! readelf -l "$output" | grep -q INTERP; then
        status=ASSERT_FAIL
        detail=dynamic_binary_missing_interp
      fi
    fi

    if [ "$status" = PASS ] && [ "$feature" = asan ]; then
      if "$output" >> "$log" 2>&1; then
        status=ASSERT_FAIL
        detail=asan_did_not_detect_oob
      elif grep -q AddressSanitizer "$log"; then
        detail=asan_detected_oob
      else
        status=RUN_FAIL
        detail=asan_runtime_failed_without_report
      fi
    elif [ "$status" = PASS ] && ! "$output" >> "$log" 2>&1; then
      status=RUN_FAIL
      detail=execution_failed
    fi
    record "$status" "$bytes" "$detail"
    echo "$status $linker/$feature ($bytes bytes, expected $expect)"
  done
done

echo "Results: $CSV"
if [ "$mismatches" -ne 0 ]; then
  echo "$mismatches result(s) differ from pinned expectations" >&2
  exit 1
fi
