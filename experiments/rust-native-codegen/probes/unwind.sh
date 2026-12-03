#!/bin/sh
# Panic-unwind compatibility probe: builds probes/unwind/main.rs (no -Cpanic=abort)
# with llvm, clif and clif-llvmstd, and records build and run exit codes plus
# whether the "caught unwind probe" line appeared. Output: fresh work/out/unwind-<stamp>/ and
# work/results/unwind-<stamp>.txt per run; nothing is overwritten.
set -eu -C
ulimit -c 0

export RUSTUP_TOOLCHAIN=nightly-2026-11-30
PROBES=$(dirname "$0")
EXP=$(cd "$PROBES/.." && pwd)
DIST=$EXP/work/rustc_codegen_cranelift/dist
OUT=$EXP/work/out
RESULTS=$EXP/work/results
SRC=$EXP/probes/unwind/main.rs
STAMP=$(date -u +%Y%m%dT%H%M%SZ)-$$
if [ -L "$EXP/work" ] || [ -L "$OUT" ] || [ -L "$RESULTS" ]; then
    echo "refusing to write: work, work/out or work/results is a symlink" >&2
    exit 1
fi
mkdir -p "$OUT" "$RESULTS"
OUT=$OUT/unwind-$STAMP
mkdir "$OUT"
RESULT=$RESULTS/unwind-$STAMP.txt
for f in "$DIST/bin/rustc-clif" "$DIST/lib/librustc_codegen_cranelift.so"; do
    [ -f "$f" ] || { echo "missing: $f (clif cases need the built backend)" >&2; exit 1; }
done
command -v rustc >/dev/null 2>&1 || { echo "missing tool: rustc" >&2; exit 1; }

probe() {
    cfg=$1
    shift
    exe=$OUT/unwind-$cfg
    build=0
    "$@" --edition 2024 -Copt-level=0 -Cdebuginfo=0 -o "$exe" "$SRC" 2>"$OUT/unwind-$cfg.build.log" || build=$?
    run=n/a
    caught=no
    if [ "$build" -eq 0 ]; then
        run=0
        "$exe" >"$OUT/unwind-$cfg.run.log" 2>&1 || run=$?
        match=0
        grep -Fxq 'caught unwind probe' "$OUT/unwind-$cfg.run.log" || match=$?
        case $match in
            0) caught=yes ;;
            1) ;;
            *) return "$match" ;;
        esac
    fi
    echo "$cfg: build_exit=$build run_exit=$run caught=$caught"
}

{
    probe llvm rustc
    probe clif "$DIST/bin/rustc-clif"
    probe clif-llvmstd rustc -Zcodegen-backend="$DIST/lib/librustc_codegen_cranelift.so"
    probe clif-llvmstd-explicit-unwind rustc -Zcodegen-backend="$DIST/lib/librustc_codegen_cranelift.so" -Cpanic=unwind
} > "$RESULT"
cat "$RESULT"
