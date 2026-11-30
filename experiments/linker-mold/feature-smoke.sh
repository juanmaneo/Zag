#!/bin/sh
# Exercise rustc linker features with GNU ld, LLD, mold, and Wild.
#
# Usage: sh experiments/linker-mold/feature-smoke.sh
# CSV results are written to results/feature-smoke.csv; compiler/linker logs
# are written under the ignored bench/feature-smoke directory.
set -u

ROOT=$(git rev-parse --show-toplevel)
EXP="$ROOT/experiments/linker-mold"
WORK="$EXP/bench/feature-smoke"
CSV="$EXP/results/feature-smoke.csv"
RUSTC=${ZAG_RUSTC:-rustc}
mkdir -p "$WORK"
: > "$CSV"
echo "linker,feature,status,bytes,detail" >> "$CSV"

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

for linker in ld lld mold wild; do
  case $linker in
    ld) path=ld ;;
    lld) path=lld ;;
    mold) path="$EXP/mold/target/release/mold" ;;
    wild) path="$EXP/wild/target/release/wild" ;;
  esac

  for feature in dynamic lto static gc-sections version-script asan; do
    output="$WORK/$linker-$feature"
    log="$WORK/$linker-$feature.log"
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
    esac

    if ! "$RUSTC" "$source" -o "$output" --edition=2021 \
      -C linker=clang -C "link-arg=-fuse-ld=$path" $flags > "$log" 2>&1; then
      echo "$linker,$feature,LINK_FAIL,0,see bench/feature-smoke/$linker-$feature.log" >> "$CSV"
      echo "FAIL $linker/$feature: link failed"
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
    echo "$linker,$feature,$status,$bytes,$detail" >> "$CSV"
    echo "$status $linker/$feature ($bytes bytes)"
  done
done

echo "Results: $CSV"
