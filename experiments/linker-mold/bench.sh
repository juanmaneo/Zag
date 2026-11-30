#!/bin/sh
# Benchmark final-link time for real Rust projects with GNU ld, lld, mold,
# and Wild. A single Cargo rebuild captures rustc's linker arguments; repeated
# samples replay those same codegen inputs with a randomized linker order.
#
# Usage: ZAG_BENCH_RUNS=8 sh experiments/linker-mold/bench.sh [project ...]
# Project checkouts and logs live in the gitignored bench/ directory.
set -u

ROOT=$(git rev-parse --show-toplevel)
EXP="$ROOT/experiments/linker-mold"
BENCH="$EXP/bench"
PROJECTS="$BENCH/projects"
RESULTS="$EXP/results"
RUNS=${ZAG_BENCH_RUNS:-8}
LINKERS="ld lld mold wild"

case $RUNS in
  ''|*[!0-9]*) echo "ZAG_BENCH_RUNS must be a positive integer" >&2; exit 2 ;;
  0) echo "ZAG_BENCH_RUNS must be a positive integer" >&2; exit 2 ;;
esac
command -v shuf >/dev/null 2>&1 || { echo "shuf is required for randomized linker ordering" >&2; exit 2; }
command -v strace >/dev/null 2>&1 || { echo "strace is required to verify linker identity" >&2; exit 2; }

mkdir -p "$RESULTS" "$PROJECTS"

{
  echo "date:  $(date -Is)"
  echo "rustc: $(rustc --version)"
  echo "clang: $(clang --version | sed -n '1p')"
  echo "GNU ld: $(ld --version | sed -n '1p')"
  echo "LLD: $(ld.lld --version | sed -n '1p')"
  echo "mold: $("$EXP/mold/target/release/mold" --version)"
  echo "Wild: $("$EXP/wild/target/release/wild" --version)"
  echo "cpus: $(nproc)"
  echo "rounds: $RUNS randomized rounds per project; each linker warmed once first"
} > "$RESULTS/env.txt"

CSV="$RESULTS/results.csv"
echo "project,linker,run,linker_ms,build_ms,bytes,status" > "$CSV"

# name:leaf_source_relative_to_project:binary_name
for spec in \
  "fd:src/main.rs:fd" \
  "ripgrep:crates/core/main.rs:rg" \
  "bat:src/bin/bat/main.rs:bat" \
  "tokei:src/main.rs:tokei"
do
  name=${spec%%:*}
  rest=${spec#*:}
  leaf=${rest%%:*}
  bin=${rest#*:}
  dir="$PROJECTS/$name"

  case $# in
    0) ;;
    *) case " $* " in *" $name "*) ;; *) continue ;; esac ;;
  esac

  if [ ! -d "$dir" ]; then
    echo "== $name: MISSING checkout, skipping"
    echo "$name,none,0,0,0,0,NO_CHECKOUT" >> "$CSV"
    continue
  fi

  mkdir -p "$dir/.cargo"
  cat > "$dir/.cargo/config.toml" <<EOF
[target.x86_64-unknown-linux-gnu]
linker = "$EXP/ld-swap.sh"
EOF

  echo "== $name: warm-up build (GNU ld, untimed)"
  if ! (cd "$dir" && ZAG_LD=ld cargo build --release --quiet > "$BENCH/$name.warmup.log" 2>&1); then
    echo "== $name: WARMUP FAILED (see bench/$name.warmup.log)"
    echo "$name,none,0,0,0,0,WARMUP_FAIL" >> "$CSV"
    continue
  fi

  args_file="$BENCH/$name.link-args"
  objects_dir="$BENCH/$name.objects"
  build_log="$BENCH/$name.capture.log"
  : > "$args_file"
  : > "$build_log"
  mkdir -p "$objects_dir"
  if ! touch "$dir/$leaf"; then
    echo "== $name: cannot touch leaf $leaf"
    echo "$name,none,0,0,0,0,TOUCH_FAIL" >> "$CSV"
    continue
  fi
  t0=$(date +%s%N)
  if ! (cd "$dir" && ZAG_LD=ld ZAG_LINK_ARGS_FILE="$args_file" ZAG_LINK_OBJECTS_DIR="$objects_dir" cargo build --release --quiet > "$build_log" 2>&1); then
    echo "== $name: linker-argument capture build failed (see bench/$name.capture.log)"
    echo "$name,none,0,0,0,0,CAPTURE_FAIL" >> "$CSV"
    continue
  fi
  t1=$(date +%s%N)
  build_ms=$(( (t1 - t0) / 1000000 ))
  if [ ! -s "$args_file" ]; then
    echo "== $name: no linker arguments captured"
    echo "$name,none,0,$build_ms,0,0,NO_LINK_ARGS" >> "$CSV"
    continue
  fi

  # Give every linker one unmeasured replay before collecting samples.
  for ld in $LINKERS; do
    case $ld in
      ld) path=ld ;;
      lld) path=lld ;;
      mold) path="$EXP/mold/target/release/mold" ;;
      wild) path="$EXP/wild/target/release/wild" ;;
    esac
    exec_log="$BENCH/$name.$ld.exec"
    if ! (cd "$dir" && ZAG_LD="$path" strace -f -qq -e trace=execve -s 300 -o "$exec_log" python3 -c 'import os,sys; data=open(sys.argv[1], "rb").read().rstrip(b"\0"); args=[os.fsdecode(a) for a in data.split(b"\0")]; os.execv(sys.argv[2], [sys.argv[2], *args])' "$args_file" "$EXP/ld-swap.sh" >> "$BENCH/$name.$ld.log" 2>&1); then
      echo "== $name/$ld: warm-up replay failed (see bench/$name.$ld.log)"
      echo "$name,$ld,0,0,$build_ms,0,WARMUP_FAIL" >> "$CSV"
    fi
    case $ld in
      ld) want="execve(\"$(command -v ld)\"" ;;
      lld) want='/rust-lld"' ;;
      *) want="execve(\"$path\"" ;;
    esac
    if ! grep -Fq "$want" "$exec_log"; then
      echo "== $name/$ld: linker identity check failed, expected $want in bench/$name.$ld.exec" >&2
      echo "$name,$ld,0,0,$build_ms,0,LINKER_MISMATCH" >> "$CSV"
      exit 1
    fi
    : > "$BENCH/$name.$ld.time"
  done

  for i in $(seq 1 "$RUNS"); do
    order=$(printf '%s\n' $LINKERS | shuf)
    echo "== $name: round $i/$RUNS order: $(printf '%s ' $order)"
    for ld in $order; do
      case $ld in
        ld) path=ld ;;
        lld) path=lld ;;
        mold) path="$EXP/mold/target/release/mold" ;;
        wild) path="$EXP/wild/target/release/wild" ;;
      esac
      timing_file="$BENCH/$name.$ld.time"
      if ! (cd "$dir" && ZAG_LD="$path" ZAG_LINK_TIME_FILE="$timing_file" python3 -c 'import os,sys; data=open(sys.argv[1], "rb").read().rstrip(b"\0"); args=[os.fsdecode(a) for a in data.split(b"\0")]; os.execv(sys.argv[2], [sys.argv[2], *args])' "$args_file" "$EXP/ld-swap.sh" >> "$BENCH/$name.$ld.log" 2>&1); then
        echo "== $name/$ld: replay failed on round $i (see bench/$name.$ld.log)"
        echo "$name,$ld,$i,0,$build_ms,0,FAIL" >> "$CSV"
        continue
      fi
      elapsed=$(sed -n '$p' "$timing_file" | cut -d, -f1)
      result=$(sed -n '$p' "$timing_file" | cut -d, -f2)
      bytes=0
      status=OK
      if [ -f "$dir/target/release/$bin" ]; then
        bytes=$(stat -c%s "$dir/target/release/$bin")
      else
        status=NO_BINARY
      fi
      [ "$result" = 0 ] || status=FAIL
      echo "$name,$ld,$i,$elapsed,$build_ms,$bytes,$status" >> "$CSV"
    done
  done
done

echo "== done, results in $CSV"
