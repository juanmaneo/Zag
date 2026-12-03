#!/bin/sh
# Compares the LLVM and Cranelift backends on the probes in this directory.
#
# Sections are run one at a time (see README.md for the methodology):
#   setup            record the environment and check which backend each row loads
#   compile-single   compile hello and generics_iter at opt-level 0 and 3
#   compile-rg       compile ripgrep: release (clean), dev (clean), dev (incremental)
#   run              time the single-file binaries and the ripgrep release binary
#   size             record binary sizes
#   check            compare program output across configurations
#   summary          write results/summary.md from the hyperfine JSON
#
# Configurations (all with panic=abort, same toolchain, same flags):
#   llvm           stock rustc: LLVM codegen, LLVM-built sysroot
#   clif           upstream dist: rustc-clif, Cranelift codegen, Cranelift-built sysroot
#   clif-llvmstd   rustc -Zcodegen-backend=<cg_clif>: Cranelift codegen, LLVM-built sysroot
#
# Generated files go under work/ (git-ignored).
set -eu

TOOLCHAIN=nightly-2026-11-30
export RUSTUP_TOOLCHAIN=$TOOLCHAIN

EXP=$(cd "$(dirname "$0")/.." && pwd)
SELF=$EXP/probes/bench.sh
WORK=$EXP/work
OUT=$WORK/out
RESULTS=$WORK/results
TARGETS=$WORK/targets
DIST=$WORK/rustc_codegen_cranelift/dist
CG_DLL=$DIST/lib/librustc_codegen_cranelift.so
RIPGREP=$WORK/ripgrep
RG_MAIN=$RIPGREP/crates/core/main.rs
CORPUS=$(rustc --print sysroot)/lib/rustlib/src/rust/library

mkdir -p "$OUT" "$RESULTS" "$TARGETS"

# Single-file rustc command for a configuration.
rustc_cmd() {
    case $1 in
        llvm) echo rustc ;;
        clif) echo "$DIST/bin/rustc-clif" ;;
        clif-llvmstd) echo "rustc -Zcodegen-backend=$CG_DLL" ;;
    esac
}

# Environment assignments that route a cargo build through a configuration.
cargo_env() {
    case $1 in
        llvm) ;;
        clif) echo "RUSTC=$DIST/bin/rustc-clif" ;;
        clif-llvmstd) echo "RUSTFLAGS=-Zcodegen-backend=$CG_DLL" ;;
    esac
}

# Cargo profile overrides shared by every configuration.
profile_env() {
    case $1 in
        release) echo "CARGO_PROFILE_RELEASE_DEBUG=0 CARGO_PROFILE_RELEASE_PANIC=abort" ;;
        dev) echo "CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_DEV_PANIC=abort" ;;
    esac
}

# cargo build command for ripgrep: config profile target-dir
cargo_build_cmd() {
    profile_flag=
    [ "$2" = release ] && profile_flag=--release
    echo "env $(cargo_env "$1") $(profile_env "$2") cargo build $profile_flag --offline -p ripgrep --target-dir $3"
}

log_load() {
    echo "$1: $(uptime)" >> "$RESULTS/load.log"
}

# The incremental ripgrep row edits one comment line in the binary crate
# before each rebuild, so the dependency graph stays cached.
bump_rg() {
    sed -i '/^\/\/ zag-bench /d' "$RG_MAIN"
    printf '// zag-bench %s\n' "$(date +%s%N)" >> "$RG_MAIN"
}

restore_rg() {
    sed -i '/^\/\/ zag-bench /d' "$RG_MAIN"
}

setup() {
    {
        echo "date: $(date -Is)"
        echo "host: $(uname -a)"
        echo "cpu: $(grep -m1 'model name' /proc/cpuinfo | cut -d: -f2- | sed 's/^ //')"
        echo "logical cpus: $(nproc)"
        echo "governor: $(cat /sys/devices/system/cpu/cpu0/cpufreq/scaling_governor 2>/dev/null || echo unknown)"
        echo "memory: $(free -g | awk '/^Mem:/{print $2 " GiB"}')"
        echo "toolchain: $TOOLCHAIN"
        echo "rustc: $(rustc -vV | tr '\n' ' ')"
        echo "rustc-clif: $("$DIST/bin/rustc-clif" -vV | tr '\n' ' ')"
        echo "cargo: $(cargo -V)"
        echo "hyperfine: $(hyperfine --version)"
        echo "rg source: git archive 3e85c6c148fdce38a99ceeb9d2780dc7b03b4a4f (experiments/linker-mold/bench/projects/ripgrep), Cargo.lock $(sha256sum "$RIPGREP/Cargo.lock" | cut -d' ' -f1)"
        echo "uptime: $(uptime)"
    } > "$RESULTS/env.txt"
    cat "$RESULTS/env.txt"

    # Each row must load its own backend; strace records the dylibs opened.
    for cfg in llvm clif clif-llvmstd; do
        strace -f -e trace=openat -o "$WORK/strace-$cfg.log" \
            $(rustc_cmd "$cfg") -Copt-level=0 -Cpanic=abort --edition 2024 \
            -o "$WORK/strace-hello-$cfg" "$EXP/probes/hello/main.rs"
        echo "$cfg: cg_clif dylib opens=$(grep -c 'librustc_codegen_cranelift' "$WORK/strace-$cfg.log") llvm-codegen opens=$(grep -c 'librustc_codegen_llvm' "$WORK/strace-$cfg.log")"
    done | tee "$RESULTS/backend-check.txt"
}

compile_single() {
    log_load compile-single-start
    for prog in hello generics_iter; do
        for opt in 0 3; do
            for cfg in llvm clif clif-llvmstd; do
                exe=$OUT/$prog-$cfg-O$opt
                # -N: no shell. Paths contain no spaces.
                hyperfine -N --warmup 2 --runs 10 \
                    --prepare "rm -f $exe" \
                    -n "$cfg" --export-json "$RESULTS/compile-$prog-$cfg-O$opt.json" \
                    "$(rustc_cmd "$cfg") -Copt-level=$opt -Cpanic=abort -Cdebuginfo=0 --edition 2024 -o $exe $EXP/probes/$prog/main.rs"
            done
        done
    done
    log_load compile-single-end
}

compile_rg() {
    log_load compile-rg-start
    restore_rg
    cd "$RIPGREP"
    for cfg in llvm clif clif-llvmstd; do
        t=$TARGETS/rg-$cfg-release
        hyperfine --warmup 1 --runs 5 \
            --prepare "rm -rf $t" \
            -n "$cfg" --export-json "$RESULTS/compile-rg-release-clean-$cfg.json" \
            "$(cargo_build_cmd "$cfg" release "$t")"
        cp "$t/release/rg" "$OUT/rg-$cfg-release"

        t=$TARGETS/rg-$cfg-dev
        hyperfine --warmup 1 --runs 5 \
            --prepare "rm -rf $t" \
            -n "$cfg" --export-json "$RESULTS/compile-rg-dev-clean-$cfg.json" \
            "$(cargo_build_cmd "$cfg" dev "$t")"
        cp "$t/debug/rg" "$OUT/rg-$cfg-dev"

        # The last clean dev build above leaves a warm target directory.
        hyperfine --warmup 1 --runs 5 \
            --prepare "sh $SELF bump-rg" \
            -n "$cfg" --export-json "$RESULTS/compile-rg-dev-incr-$cfg.json" \
            "$(cargo_build_cmd "$cfg" dev "$t")"
    done
    restore_rg
    log_load compile-rg-end
}

run_all() {
    log_load run-start
    for opt in 0 3; do
        runs=10
        [ "$opt" = 0 ] && runs=5
        for cfg in llvm clif clif-llvmstd; do
            hyperfine -N --warmup 1 --runs "$runs" --output null \
                -n "$cfg" --export-json "$RESULTS/run-generics_iter-$cfg-O$opt.json" \
                "$OUT/generics_iter-$cfg-O$opt"
        done
    done
    for cfg in llvm clif clif-llvmstd; do
        hyperfine --warmup 2 --runs 10 --output null \
            -n "$cfg" --export-json "$RESULTS/run-rg-release-$cfg.json" \
            "sh $EXP/probes/rg-workload.sh $OUT/rg-$cfg-release $CORPUS"
    done
    log_load run-end
}

size_report() {
    out=$RESULTS/size.tsv
    printf 'binary\tbytes\ttext\tdata\tbss\n' > "$out"
    for f in "$OUT"/*; do
        printf '%s\t%s\t%s\n' "$(basename "$f")" "$(stat -c %s "$f")" \
            "$(size -B "$f" | awk 'NR==2{print $1 "\t" $2 "\t" $3}')" >> "$out"
    done
    cat "$out"
}

check() {
    out=$RESULTS/check.txt
    tmp=$WORK/check.out
    : > "$out"
    for label in hello-O0 hello-O3 generics_iter-O0 generics_iter-O3 rg-release rg-dev; do
        ref=
        for cfg in llvm clif clif-llvmstd; do
            case $label in
                rg-*) bin=$OUT/rg-$cfg-${label#rg-} ;;
                *) bin=$OUT/${label%-*}-$cfg-${label##*-} ;;
            esac
            case $label in
                rg-*) sh "$EXP/probes/rg-workload.sh" "$bin" "$CORPUS" > "$tmp" ;;
                *) "$bin" > "$tmp" ;;
            esac
            sum=$(md5sum < "$tmp" | cut -d' ' -f1)
            [ -n "$ref" ] || ref=$sum
            if [ "$sum" = "$ref" ]; then verdict=PASS; else verdict=FAIL; fi
            echo "$label $cfg $sum $verdict" >> "$out"
        done
    done
    rm -f "$tmp"
    cat "$out"
    if grep -q FAIL "$out"; then
        echo "output mismatch between configurations" >&2
        exit 1
    fi
}

summary() {
    out=$RESULTS/summary.md
    {
        echo "| Result file | Config | runs | median s | min s | max s | user+sys mean s |"
        echo "|---|---|---|---|---|---|---|"
        for f in "$RESULTS"/compile-*.json "$RESULTS"/run-*.json; do
            [ -e "$f" ] || continue
            name=$(basename "$f" .json)
            jq -r --arg name "$name" '.results[] | "| \($name) | \(.command) | \(.times | length) | \(.median | . * 1000 | round / 1000) | \(.min | . * 1000 | round / 1000) | \(.max | . * 1000 | round / 1000) | \(.user + .system | . * 1000 | round / 1000) |"' "$f"
        done
        echo
        echo "| Binary | bytes | text | data | bss |"
        echo "|---|---|---|---|---|"
        tail -n +2 "$RESULTS/size.tsv" | awk -F'\t' '{print "| " $1 " | " $2 " | " $3 " | " $4 " | " $5 " |"}'
    } > "$out"
    cat "$out"
}

case ${1:-} in
    setup) setup ;;
    compile-single) compile_single ;;
    compile-rg) compile_rg ;;
    run) run_all ;;
    size) size_report ;;
    check) check ;;
    summary) summary ;;
    bump-rg) bump_rg ;;
    restore-rg) restore_rg ;;
    *)
        echo "usage: sh $0 {setup|compile-single|compile-rg|run|size|check|summary}" >&2
        exit 2
        ;;
esac
