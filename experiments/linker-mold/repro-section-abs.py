#!/usr/bin/env python3
"""Reproduce mold issue #1741: a section symbol with SHN_ABS.

Compiles a small C object, rewrites the st_shndx of every STT_SECTION symbol
to SHN_ABS (0xfff1), then links it with each requested linker and reports the
exit status. Only the object is patched; the C source is valid.

Usage: python3 repro-section-abs.py <work-dir> [linker ...]
Each linker is a path or name passed to clang via -fuse-ld=.
"""

import os
import struct
import subprocess
import sys

SHT_SYMTAB = 2
STT_SECTION = 3
SHN_ABS = 0xFFF1
SHN_LORESERVE = 0xFF00

SRC = """\
#include <stdio.h>
static int counter = 1;
const char *msg = "hello";
int bump(void) { return ++counter; }
int main(void) { puts(msg); return bump() == 2 ? 0 : 1; }
"""


def patch_section_symbols(path):
    with open(path, "rb") as f:
        data = bytearray(f.read())
    shoff, = struct.unpack_from("<Q", data, 0x28)
    shentsize, shnum = struct.unpack_from("<HH", data, 0x3A)
    patched = 0
    for i in range(shnum):
        off = shoff + i * shentsize
        sh_type, = struct.unpack_from("<I", data, off + 4)
        if sh_type != SHT_SYMTAB:
            continue
        sym_off, sym_size = struct.unpack_from("<QQ", data, off + 0x18)
        entsize = 24
        for s in range(sym_off, sym_off + sym_size, entsize):
            st_info = data[s + 4]
            st_shndx, = struct.unpack_from("<H", data, s + 6)
            if st_info & 0xF == STT_SECTION and 0 < st_shndx < SHN_LORESERVE:
                struct.pack_into("<H", data, s + 6, SHN_ABS)
                patched += 1
    with open(path, "wb") as f:
        f.write(data)
    return patched


def run(cmd, cwd):
    proc = subprocess.run(cmd, cwd=cwd, capture_output=True, text=True)
    return proc.returncode, (proc.stdout + proc.stderr).strip()


def main():
    if len(sys.argv) < 2:
        sys.exit(__doc__)
    work = os.path.abspath(sys.argv[1])
    linkers = sys.argv[2:] or ["ld", "lld"]
    os.makedirs(work, exist_ok=True)
    src = os.path.join(work, "repro.c")
    obj = os.path.join(work, "repro.o")
    with open(src, "w") as f:
        f.write(SRC)
    run(["clang", "-c", "-O0", "-fPIC", src, "-o", obj], work)

    print("## sanity: unpatched object")
    for linker in linkers:
        out = os.path.join(work, f"unpatched-{os.path.basename(linker)}")
        code, log = run(["clang", f"-fuse-ld={linker}", obj, "-o", out], work)
        ran = subprocess.run([out], capture_output=True).returncode if code == 0 else None
        print(f"{linker}: link exit {code}, run exit {ran}")
        if code:
            print(log.splitlines()[0] if log else "")

    patched = os.path.join(work, "patched.o")
    with open(obj, "rb") as src_f, open(patched, "wb") as dst_f:
        dst_f.write(src_f.read())
    count = patch_section_symbols(patched)
    print(f"## patched {count} STT_SECTION symbols to SHN_ABS")
    for linker in linkers:
        out = os.path.join(work, f"patched-{os.path.basename(linker)}")
        code, log = run(["clang", f"-fuse-ld={linker}", patched, "-o", out], work)
        print(f"{linker}: link exit {code}")
        for line in log.splitlines()[:3]:
            print(f"    {line}")


if __name__ == "__main__":
    main()
