#!/bin/sh
# Linker swap shim used by the linker-mold benchmark harness.
#
# The cargo config of every benchmarked project points at this script, so
# switching linkers never invalidates cargo's fingerprints: dependencies are
# compiled once and only the leaf crate relinks. The actual linker is chosen
# via $ZAG_LD (a -fuse-ld argument for clang).
exec clang -fuse-ld="${ZAG_LD:-ld}" "$@"
