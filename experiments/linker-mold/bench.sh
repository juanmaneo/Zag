#!/bin/sh
# Benchmark harness for experiments/linker-mold.
#
# Measures final-crate link time of real Rust projects with GNU ld, lld, mold
# and wild. See ld-swap.sh for how linker switching stays fingerprint-stable.
#
# Results land in experiments/linker-mold/results/ (committed); project
# checkouts and logs live in experiments/linker-mold/bench/ (gitignored).
#
# Usage: sh experiments/linker-mold/bench.sh [project ...]
set -u

ROOT=$(git rev-parse --show-toplevel)
EXP="$ROOT/experiments/linker-mold"
BENCH="$EXP/bench"
PROJECTS="$BENCH/projects"
RESULTS="$EXP/results"
RUNS=5
LINKERS="ld lld mold wild"

mkdir -p "$RESULTS" "$PROJECTS"

{
  echo "date:  $(date -Is)"
  echo "rustc: $(rustc --version)"
  echo "clang: $(clang --version | head -1)"
  echo "mold:  $(git -C "$EXP/mold" rev-parse --short HEAD)"
  echo "wild:  $(git -C "$EXP/wild" rev-parse --short HEAD)"
  echo "cpus:  $(nproc)"
  echo "runs:  $RUNS"
} > "$RESULTS/env.txt"

CSV="$RESULTS/results.csv"
echo "project,linker,run,ms,bytes,status" > "$CSV"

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

  if [ ! -d "$dir" ]; then
    echo "== $name: MISSING checkout, skipping"
    echo "$name,none,0,0,0,NO_CHECKOUT" >> "$CSV"
    continue
  fi

  mkdir -p "$dir/.cargo"
  cat > "$dir/.cargo/config.toml" <<EOF
[target.x86_64-unknown-linux-gnu]
linker = "$EXP/ld-swap.sh"
EOF

  echo "== $name: warm-up build (gnu ld, untimed)"
  if ! (cd "$dir" && ZAG_LD=ld cargo build --release --quiet > "$BENCH/$name.warmup.log" 2>&1); then
    echo "== $name: WARMUP FAILED (see bench/$name.warmup.log)"
    echo "$name,none,0,0,0,WARMUP_FAIL" >> "$CSV"
    continue
  fi

  for ld in $LINKERS; do
    case $ld in
      ld)   path=ld ;;
      lld)  path=lld ;;
      mold) path="$EXP/mold/target/release/mold" ;;
      wild) path="$EXP/wild/target/release/wild" ;;
    esac
    : > "$BENCH/$name.$ld.log"
    ok=1
    for i in $(seq 1 "$RUNS"); do
      if ! touch "$dir/$leaf"; then
        echo "== $name/$ld: cannot touch leaf $leaf"
        ok=0
        break
      fi
      t0=$(date +%s%N)
      if ! (cd "$dir" && ZAG_LD="$path" cargo build --release --quiet >> "$BENCH/$name.$ld.log" 2>&1); then
        echo "== $name/$ld: LINK FAILED on run $i (see bench/$name.$ld.log)"
        ok=0
        break
      fi
      t1=$(date +%s%N)
      ms=$(( (t1 - t0) / 1000000 ))
      bytes=$(stat -c%s "$dir/target/release/$bin")
      echo "$name,$ld,$i,$ms,$bytes,OK" >> "$CSV"
    done
    [ "$ok" -eq 1 ] || echo "$name,$ld,0,0,0,FAIL" >> "$CSV"
  done
done

echo "== done, results in $CSV"
