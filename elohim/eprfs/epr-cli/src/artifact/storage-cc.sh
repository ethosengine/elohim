#!/usr/bin/bash
# Materialized in a per-input pool directory. Capture successful object bytes
# before Make moves or removes them. One file per invocation avoids interleaving.
set -eu
compiler='@GCC@'
"$compiler" "$@"
compile=false
output=
previous=
for arg in "$@"; do
    if [[ "$previous" == -o ]]; then output=$arg; fi
    if [[ "$arg" == -c ]]; then compile=true; fi
    previous=$arg
done
if [[ "$compile" == true && "$output" == *.o && -f "$output" ]]; then
    digest=$(/usr/bin/sha256sum < "$output")
    receipt=$(/usr/bin/mktemp '@LOG@/compile.XXXXXXXX')
    printf '%s\0' "${digest%% *}" "$PWD" "$compiler" "$@" > "$receipt"
fi
