#!/bin/sh
# Build one C file against the Relibc sysroot with the same dynamic-link flags
# as relibc's tests/Makefile (ld64.so.1 interpreter, -lc from the sysroot).
#
# Usage: relibc-cc.sh SRC.c OUT [extra cc flags...]
#
# Requires `make install` to have populated relibc-src/sysroot (see README).
set -eu

here=$(cd "$(dirname "$0")" && pwd)
relibc=$here/../relibc-src
sysroot=$relibc/sysroot/x86_64-unknown-linux-gnu

if [ ! -d "$sysroot/lib" ]; then
    echo "relibc sysroot not found at $sysroot" >&2
    exit 1
fi

src=$1
out=$2
shift 2

exec "${CC:-x86_64-linux-gnu-gcc}" "$src" -o "$out" \
    -fno-builtin -fno-stack-protector -Wall -Wextra -Werror \
    -Wno-deprecated-declarations -pedantic -g -I "$relibc/tests" \
    -nostdinc -nostdlib -isystem "$sysroot/include" \
    "$sysroot/lib/crt0.o" "$sysroot/lib/crti.o" "$sysroot/lib/crtn.o" \
    -Wl,--enable-new-dtags -Wl,-export-dynamic \
    -Wl,-dynamic-linker="$sysroot/lib/ld64.so.1" \
    -Wl,-rpath="$sysroot/lib:\$ORIGIN" -L "$sysroot/lib" -lc -fpic \
    "$@"
