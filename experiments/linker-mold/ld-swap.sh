#!/bin/sh
# Linker shim for the linker-mold benchmark harness. It can capture rustc's
# linker arguments once, then replay those same object inputs for fair samples.
set +e
if [ -n "${ZAG_LINK_ARGS_FILE:-}" ]; then
  python3 -c 'import os,shutil,sys; target,objects=sys.argv[1:3]; args=sys.argv[3:]; os.makedirs(objects,exist_ok=True); saved=[]
for i,arg in enumerate(args):
 if arg and not arg.startswith("-") and os.path.isfile(arg) and (i == 0 or args[i-1] != "-o"):
  dest=os.path.join(objects,f"{i}-{os.path.basename(arg)}"); shutil.copy2(arg,dest); arg=dest
 saved.append(arg)
open(target,"wb").write(b"\0".join(a.encode() for a in saved)+b"\0")' "$ZAG_LINK_ARGS_FILE" "$ZAG_LINK_OBJECTS_DIR" "$@"
fi
start=$(date +%s%N)
clang -fuse-ld="${ZAG_LD:-ld}" "$@"
status=$?
end=$(date +%s%N)
if [ -n "${ZAG_LINK_TIME_FILE:-}" ]; then
  printf '%s,%s\n' "$(( (end - start) / 1000000 ))" "$status" >> "$ZAG_LINK_TIME_FILE"
fi
exit "$status"
