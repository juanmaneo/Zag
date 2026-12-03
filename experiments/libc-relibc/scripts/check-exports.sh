#!/bin/sh
# Report which symbols the Relibc sysroot libc.so defines, for the names that
# Rust std needs and that shims/relibc_std_shim.c currently provides.
#
# Usage: check-exports.sh [LOG]   (default LOG: out/exports-check-<UTC stamp>.log)
# An existing LOG is never overwritten.
# Missing exports are reported without failing the check.
set -eu -C

here=$(cd "$(dirname "$0")" && pwd)
relibc=$here/../relibc-src
libc=$relibc/sysroot/x86_64-unknown-linux-gnu/lib/libc.so
log=${1:-$here/../out/exports-check-$(date -u +%Y%m%dT%H%M%SZ)-$$.log}

if [ ! -f "$libc" ]; then
    echo "relibc libc.so not found at $libc" >&2
    exit 1
fi

# Refuse to overwrite anything or write through a symlink.
if [ -L "$log" ]; then
    echo "refusing to write log: $log is a symlink" >&2
    exit 1
fi
if [ -e "$log" ]; then
    echo "refusing to overwrite existing log: $log" >&2
    exit 1
fi

mkdir -p "$(dirname "$log")"
for tool in nm git; do
    command -v "$tool" >/dev/null 2>&1 || { echo "missing tool: $tool" >&2; exit 1; }
done
defined=$(nm -D --defined-only "$libc")

# The checkout HEAD may differ from the revision that built the sysroot, and the
# mtime is only the file's modification time; neither proves the build's source.
if head=$(git -C "$relibc" rev-parse HEAD 2>&1); then
    head_note="$head (checkout HEAD; may differ from the built sysroot)"
else
    head_note="unavailable: $head"
fi
mtime=$(date -u -r "$libc" '+%Y-%m-%dT%H:%M:%SZ')

{
    echo "# libc.so: $libc"
    echo "# libc.so mtime (UTC): $mtime"
    echo "# libc.so build revision: not verified"
    printf '# relibc checkout HEAD: %s\n' "$head_note"
    for sym in mmap64 open64 lseek64 fstat64 stat64 __xpg_strerror_r \
        strerror_r pthread_getattr_np pthread_setname_np _dl_find_object \
        dl_iterate_phdr; do
        # Types T (global) and W (weak); name may carry @VER or @@VER.
        if printf '%s\n' "$defined" |
            grep -Eq " [TW] $sym(@@?[^ ]+)?\$"; then
            echo "PRESENT $sym"
        else
            echo "MISSING $sym"
        fi
    done
} > "$log"
cat "$log"
