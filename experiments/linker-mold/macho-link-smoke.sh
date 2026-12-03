#!/bin/sh
# Link-only Mach-O smoke test: compile a tiny arm64-apple-macos object and link
# it with mold (as ld64.mold) and ld64.lld. Nothing is executed: there is no
# macOS host here. The result shows whether mold writes a plausible MH_EXECUTE
# image from a stub libSystem.tbd, not that the binary runs.
#
# Requires: clang, llvm-objdump, ld64.lld, and the mold release binary. Outputs
# go to the gitignored bench/macho/ directory.
set -u

EXP=$(cd "$(dirname "$0")" && pwd)
OUT="$EXP/bench/macho"
mkdir -p "$OUT"
cd "$OUT" || exit 2

ln -sf "$EXP/mold/target/release/mold" ld64.mold
cat > libSystem.tbd <<'EOF'
--- !tapi-tbd
tbd-version: 4
targets: [ arm64-macos ]
install-name: '/usr/lib/libSystem.B.dylib'
exports:
  - targets: [ arm64-macos ]
    symbols: [ _puts ]
EOF
printf '%s\n' 'int counter = 7;' 'int bump(void) { return ++counter; }' \
  'int main(void) { return bump() == 8 ? 0 : 1; }' > t.c
clang --target=arm64-apple-macos11 -c -O1 -ffreestanding -fno-builtin t.c -o t.o || exit 2

status=0
for l in ./ld64.mold ld64.lld; do
  n=$(basename "$l")
  rm -f "out-$n"
  "$l" -arch arm64 -platform_version macos 11.0 11.0 -e _main -L. -lSystem -o "out-$n" t.o > "$n.log" 2>&1
  code=$?
  echo "$n: link exit $code"
  if [ "$code" -eq 0 ]; then
    llvm-objdump --macho --private-headers "out-$n" | grep -A1 'magic' | tail -n 1 | sed 's/^/  /'
  else
    sed -n '1p' "$n.log" | sed 's/^/  /'
    [ "$n" = ld64.mold ] && status=1
  fi
done
exit $status
