#!/bin/sh
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
cargo_home=${CARGO_HOME:-$HOME/.cargo}
paths=$(mktemp)
trap 'rm -f "$paths"' EXIT

status=0
LC_ALL=C grep -a -r -o -E '/(Users|home)/[^/[:space:]]+/[[:print:]]*' -- "$@" > "$paths" || status=$?
[ "$status" -le 1 ] || exit "$status"
if [ ! -s "$paths" ]; then
    status=0
    LC_ALL=C grep -a -r -o -F -e "$HOME" -e "$root" -e "$cargo_home" -- "$@" > "$paths" || status=$?
    [ "$status" -le 1 ] || exit "$status"
fi

if [ -s "$paths" ]; then
    echo "A shipped library must hold no path of the machine that built it, and these files hold some." >&2
    sort -u "$paths" | cut -c 1-300 | head -n 20 >&2
    exit 1
fi
