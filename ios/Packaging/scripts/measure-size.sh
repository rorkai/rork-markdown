#!/bin/sh
set -eu

here=$(cd "$(dirname "$0")/.." && pwd)
build=$(cd "$here/../.." && pwd)/.build/packaging
variant=${1:-plain}
. "$here/scripts/variant.sh"
apps="$build/apps/$variant/iphoneos"
scratch="$build/size/$variant"
rm -rf "$scratch"
mkdir -p "$scratch"

measure() {
    app=$1
    copy="$scratch/$app.app"
    cp -R "$apps/$app.app" "$copy"
    rm -rf "$copy/_CodeSignature" "$copy/embedded.mobileprovision"
    xcrun strip "$copy/$app"
    executable=$(stat -f %z "$copy/$app")
    frameworks=0
    for framework in "$copy"/Frameworks/*.framework; do
        [ -d "$framework" ] || continue
        binary="$framework/$(basename "$framework" .framework)"
        rm -rf "$framework/_CodeSignature"
        xcrun strip -x "$binary"
        frameworks=$((frameworks + $(stat -f %z "$binary")))
    done
    (cd "$scratch" && zip -q -9 -X -r "$app.zip" "$app.app")
    zipped=$(stat -f %z "$scratch/$app.zip")
    echo "$app $executable $frameworks $((executable + frameworks)) $zipped"
}

for app in Empty StreamOnly PrelinkedCore PrelinkedBoth Dynamic; do
    [ -d "$apps/$app.app" ] && measure "$app"
done >"$scratch/sizes.txt"

awk '
    $1 == "StreamOnly" { base_total = $4; base_zip = $5 }
    { rows[NR] = $0 }
    END {
        print "| App | Executable | Framework executables | Total | Added to total | Zipped | Added to zip |"
        print "|---|---:|---:|---:|---:|---:|---:|"
        for (i = 1; i <= NR; i++) {
            split(rows[i], f, " ")
            printf "| %s | %d | %d | %d | %+d | %d | %+d |\n", f[1], f[2], f[3], f[4], f[4] - base_total, f[5], f[5] - base_zip
        }
    }
' "$scratch/sizes.txt" | tee "$scratch/sizes.md"
