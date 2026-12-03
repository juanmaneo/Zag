#!/bin/sh
# Clang MemorySanitizer linker smoke test; each run writes a fresh directory
# bench/msan/<UTC stamp>-<pid>/ and never overwrites earlier results.
# Requires clang with the MSan runtime, readelf, timeout, and the local mold
# and Wild release binaries. Run with: sh experiments/linker-mold/msan-smoke.sh
set -eu

EXP=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
BASE="$EXP/bench/msan"
if [ -L "$EXP/bench" ] || [ -L "$BASE" ]; then
    echo "refusing to write: bench or bench/msan is a symlink" >&2
    exit 1
fi
mkdir -p "$BASE"
WORK="$BASE/$(date -u +%Y%m%dT%H%M%SZ)-$$"
mkdir "$WORK"
echo "output: $WORK"
for tool in clang readelf timeout; do
    command -v "$tool" >/dev/null 2>&1 || { echo "missing tool: $tool" >&2; exit 1; }
done
cat > "$WORK/probe.c" <<'C'
#include <stdlib.h>

int main(void) {
    int *value = malloc(sizeof(*value));
    if (!value) return 2;
    int result = *value;
    free(value);
    return result;
}
C

status=0
for linker in ld lld mold wild; do
    case "$linker" in
        ld|lld) path=$linker ;;
        mold|wild) path="$EXP/$linker/target/release/$linker" ;;
    esac
    bin="$WORK/probe-$linker"
    log="$WORK/$linker.log"

    if ! clang -O0 -g -fsanitize=memory -fPIE -pie \
        -fuse-ld="$path" "$WORK/probe.c" -o "$bin" > "$log" 2>&1; then
        echo "$linker: LINK_FAIL (see $log)"
        status=1
        continue
    fi
    # Informational only: a readelf failure must not abort the matrix.
    if ! readelf -p .comment "$bin" >> "$log" 2>&1; then
        echo "$linker: readelf failed (see $log)" >&2
    fi
    rc=0
    MSAN_OPTIONS=exitcode=1 timeout 20 "$bin" >> "$log" 2>&1 || rc=$?
    if [ "$rc" -eq 1 ] && grep -q 'MemorySanitizer: use-of-uninitialized-value' "$log"; then
        echo "$linker: PASS (exit $rc; uninitialized value reported)"
    else
        echo "$linker: RUN_FAIL (exit $rc; see $log)"
        status=1
    fi
done
exit "$status"
