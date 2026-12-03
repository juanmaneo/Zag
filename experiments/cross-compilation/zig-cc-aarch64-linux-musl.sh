#!/bin/sh
# C compiler wrapper for the cc crate. cc-rs appends --target=<rust triple>,
# which zig rejects (UnknownOperatingSystem), so drop it and pin Zig's triple.
set -eu
for arg in "$@"; do
	shift
	case $arg in
	--target=*) ;;
	*) set -- "$@" "$arg" ;;
	esac
done
exec zig cc -target aarch64-linux-musl "$@"
