#!/bin/sh
# Fixed ripgrep workload: three single-threaded searches over a library tree.
# Usage: sh rg-workload.sh <rg-binary> <corpus-dir>
set -eu

rg=$1
corpus=$2

"$rg" --no-config --sort path -c 'fn ' "$corpus"
"$rg" --no-config --sort path -c 'unsafe fn' "$corpus"
"$rg" --no-config --sort path -c 'impl<[A-Z]' "$corpus"
