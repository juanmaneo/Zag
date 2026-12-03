#!/bin/sh
# Linker driver for rustc when targeting x86_64-unknown-linux-relibc.
#
# Replaces the host C startup files with Relibc's crt0.o, points the dynamic
# linker and -L search at the Relibc sysroot, and forwards rustc's arguments.
#
# RELIBC_LINK_STAGE selects how much of the host runtime is replaced, so each
# gap can be measured separately:
#   raw            (default) only Relibc crt0, interpreter, and -L; rustc's
#                  -lgcc_s stays, and resolves to the host libgcc_s.so.1
#   static-unwind  also replaces -lgcc_s with the static libgcc_eh and libgcc
#   shim           static-unwind plus shims/relibc_std_shim.c (LFS aliases,
#                  __xpg_strerror_r, and a main-thread pthread_getattr_np
#                  wrap) compiled against Relibc's headers
#
# Usage (from cargo, via .cargo/config.toml): relibc-linker.sh <rustc link args>
set -eu

here=$(cd "$(dirname "$0")" && pwd)
root=$here/..
sysroot=$root/relibc-src/sysroot/x86_64-unknown-linux-gnu
lib=$sysroot/lib
cc=${CC:-x86_64-linux-gnu-gcc}
stage=${RELIBC_LINK_STAGE:-raw}

if [ ! -f "$lib/crt0.o" ]; then
    echo "relibc sysroot not found at $lib" >&2
    exit 1
fi

case $stage in
    raw|static-unwind|shim) ;;
    *) echo "unknown RELIBC_LINK_STAGE: $stage" >&2; exit 1 ;;
esac

if [ "$stage" != raw ]; then
    n=$#
    while [ "$n" -gt 0 ]; do
        a=$1
        shift
        n=$((n - 1))
        if [ "$a" = -lgcc_s ]; then
            set -- "$@" -Wl,-Bstatic -lgcc_eh -lgcc -Wl,-Bdynamic
        else
            set -- "$@" "$a"
        fi
    done
fi

if [ "$stage" = shim ]; then
    mkdir -p "$root/out/shim"
    "$cc" -c -fPIC -O1 -g -nostdinc -isystem "$sysroot/include" \
        "$root/shims/relibc_std_shim.c" -o "$root/out/shim/relibc_std_shim.o"
    set -- "$@" "$root/out/shim/relibc_std_shim.o" -Wl,--wrap=pthread_getattr_np
fi

exec "$cc" -nostartfiles \
    -Wl,--dynamic-linker="$lib/ld64.so.1" -Wl,-rpath,"$lib" \
    -L "$lib" "$lib/crt0.o" "$@"
