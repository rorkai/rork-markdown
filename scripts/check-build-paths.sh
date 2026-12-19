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

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
count=0
for file in "$@"; do
    count=$((count + 1))
    mkdir -p "$work/files/$count"
    cp -R -- "$file" "$work/files/$count/"
done
while archive=$(find "$work/files" -type f \( -iname '*.jar' -o -iname '*.aar' \) | sed -n 1p) && [ -n "$archive" ]; do
    mv -- "$archive" "$archive.archive"
    unzip -q "$archive.archive" -d "$archive.contents"
done

printf '%s\n' "$home_paths" "$root_paths" "$cargo_home_paths" "$extra_paths" | while IFS= read -r prefix; do
    case $prefix in
    '' | /cargo) ;;
    *) printf '%s/\n' "$prefix" ;;
    esac
done > "$work/prefixes"

status=0
LC_ALL=C grep -a -r -o -E '(^|[^[:alnum:]._/-])/+(Users|home)/+[^/[:cntrl:]][^[:cntrl:]]*' -- "$work/files" > "$work/paths" || status=$?
[ "$status" -le 1 ] || exit "$status"
status=0
LC_ALL=C grep -a -r -o -F -f "$work/prefixes" -- "$work/files" >> "$work/paths" || status=$?
[ "$status" -le 1 ] || exit "$status"

if [ -s "$work/paths" ]; then
    echo "A shipped library must hold no path of the machine that built it, and these files hold some." >&2
    sed "s|^$work/files/[0-9]*/||" "$work/paths" | sort -u | cut -c 1-300 | head -n 20 >&2
    exit 1
fi
