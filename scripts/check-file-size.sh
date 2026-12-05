#!/usr/bin/env bash
# The split gate: no production Rust file grows past what one person can hold
# in their head. CONSTRAINTS.md sets the number; this script is what enforces
# it, so a "just this once" file cannot land.
#
# Vendored third-party code is out of scope: we do not reformat someone
# else's crate, and the hub only talks to it through its public API.

set -euo pipefail

LIMIT=600
status=0

while IFS= read -r file; do
    lines=$(wc -l < "$file")
    if [ "$lines" -gt "$LIMIT" ]; then
        printf '%s: %s lines, limit %s\n' "$file" "$lines" "$LIMIT" >&2
        status=1
    fi
done < <(find crates tools -name '*.rs' -not -path '*/target/*' | sort)

if [ "$status" -eq 0 ]; then
    printf 'file size: every .rs under crates/ and tools/ is %s lines or fewer\n' "$LIMIT"
fi
exit "$status"
