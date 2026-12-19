#!/bin/sh
set -eu

root=$(CDPATH= cd -- "$(dirname "$0")/.." && pwd)
. "$root/scripts/machine-paths.sh"
extra_paths=
while [ "$#" -gt 0 ]; do
    case $1 in
    --prefix)
        extra_paths=$extra_paths$(spellings "$2")'
'
        shift 2
        ;;
    --)
        shift
        break
        ;;
    *) break ;;
    esac
done
prefixes=$(mktemp)
paths=$(mktemp)
trap 'rm -f "$prefixes" "$paths"' EXIT

printf '%s\n' "$home_paths" "$root_paths" "$cargo_home_paths" "$extra_paths" | while IFS= read -r prefix; do
    case $prefix in
    '' | /cargo) ;;
    *) printf '%s/\n' "$prefix" ;;
    esac
done > "$prefixes"

status=0
LC_ALL=C grep -a -r -o -E '(^|[^[:alnum:]._/-])/(Users|home)/+[^/[:cntrl:]][^[:cntrl:]]*' -- "$@" > "$paths" || status=$?
[ "$status" -le 1 ] || exit "$status"
status=0
LC_ALL=C grep -a -r -o -F -f "$prefixes" -- "$@" >> "$paths" || status=$?
[ "$status" -le 1 ] || exit "$status"

if [ -s "$paths" ]; then
    echo "A shipped library must hold no path of the machine that built it, and these files hold some." >&2
    sort -u "$paths" | cut -c 1-300 | head -n 20 >&2
    exit 1
fi
