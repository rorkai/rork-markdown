#!/bin/sh
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
physical_root=$(cd "$root" && pwd -P)
cargo_home=${CARGO_HOME:-$HOME/.cargo}
case $cargo_home in
/*) ;;
*) cargo_home=$physical_root/$cargo_home ;;
esac
physical_cargo_home=$(cd "$cargo_home" 2> /dev/null && pwd -P || printf '%s' "$cargo_home")
prefixes=$(mktemp)
paths=$(mktemp)
trap 'rm -f "$prefixes" "$paths"' EXIT

for prefix in "$HOME" "$root" "$physical_root" "$cargo_home" "$physical_cargo_home"; do
    case $prefix in
    / | /cargo) ;;
    *) printf '%s/\n' "$prefix" >> "$prefixes" ;;
    esac
done

status=0
LC_ALL=C grep -a -r -o -E '(^|[^[:alnum:]._/-])/(Users|home)/[^/[:cntrl:]][^[:cntrl:]]*' -- "$@" > "$paths" || status=$?
[ "$status" -le 1 ] || exit "$status"
status=0
LC_ALL=C grep -a -r -o -F -f "$prefixes" -- "$@" >> "$paths" || status=$?
[ "$status" -le 1 ] || exit "$status"

if [ -s "$paths" ]; then
    echo "A shipped library must hold no path of the machine that built it, and these files hold some." >&2
    sort -u "$paths" | cut -c 1-300 | head -n 20 >&2
    exit 1
fi
