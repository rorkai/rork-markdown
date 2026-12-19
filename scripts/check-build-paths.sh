#!/bin/sh
set -eu
unset GREP_OPTIONS GREP_COLOR GREP_COLORS UNZIP UNZIPOPT
export LC_ALL=C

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
work=$(CDPATH= cd -P -- "$work" && pwd -P)
mkdir "$work/tree"
count=0
for file in "$@"; do
    count=$((count + 1))
    mkdir "$work/tree/input-$count"
    cp -R -L -- "$file" "$work/tree/input-$count/"
done
cd "$work/tree"
count=0
while :; do
    find . -type f \( -iname '*.jar' -o -iname '*.aar' \) > "$work/found"
    archive=$(sed -n 1p "$work/found")
    [ -n "$archive" ] || break
    count=$((count + 1))
    printf 'archive-%s is %s\n' "$count" "${archive#./}" >> "$work/archives"
    mv -- "$archive" "archive-$count"
    unzip -q "archive-$count" -d "archive-$count.d" < /dev/null
done

printf '%s\n' "$home_paths" "$root_paths" "$cargo_home_paths" "$extra_paths" | while IFS= read -r prefix; do
    case $prefix in
    '' | /cargo) ;;
    *) printf '%s/\n' "$prefix" ;;
    esac
done | sort -u | awk 'last == "" || index($0, last) != 1 { print; last = $0 }' > "$work/prefixes"

status=0
grep -a -r -o -E '(^|[^[:alnum:]._/-])/+(Users|home)/+[^/[:cntrl:]][^[:cntrl:]]*' -- . > "$work/paths" || status=$?
[ "$status" -le 1 ] || exit "$status"
status=0
grep -a -r -o -F -f "$work/prefixes" -- . >> "$work/paths" || status=$?
[ "$status" -le 1 ] || exit "$status"

if [ -s "$work/paths" ]; then
    echo "A shipped library must hold no path of the machine that built it, and these files hold some." >&2
    sed 's|^\./||; s|^input-[0-9]*/||' "$work/paths" | sort -u | cut -c 1-300 | head -n 20 >&2
    if [ -f "$work/archives" ]; then
        cat "$work/archives" >&2
    fi
    exit 1
fi
