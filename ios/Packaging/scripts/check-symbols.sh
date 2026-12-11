#!/bin/sh
set -eu

here=$(cd "$(dirname "$0")/.." && pwd)
build=$(cd "$here/../.." && pwd)/.build/packaging
variant=${1:-plain}
. "$here/scripts/variant.sh"
work="$build/work/$variant"
apps="$build/apps/$variant/iphoneos"
runtime='rust_eh_personality|EMPTY_PANIC|__rust_alloc|__rust_panic_cleanup|rust_begin_unwind'
mangled='^__ZN[0-9].*17h[0-9a-f]{16}E$|^__R[A-Z]|(^|_)rust_|__rdl_|__rg_'
failures=0

fail() {
    echo "FAIL $1"
    failures=$((failures + 1))
}

library() {
    name=$1
    archive=$2
    exports=$3
    members=$(mktemp -d "$work/check.XXXXXX")
    (cd "$members" && ar -x "$archive" prelinked.o)
    nm -gUj "$members/prelinked.o" | sort -u >"$work/defined.txt"
    if diff -u "$exports" "$work/defined.txt" >"$work/defined.diff"; then
        echo "pass $name exports only its C API ($(wc -l <"$exports" | tr -d ' ') symbols)"
    else
        fail "$name exports more or less than its C API"
        cat "$work/defined.diff"
    fi
    for other in $(ar -t "$archive" | grep -v -e '^prelinked\.o$' -e '^__\.SYMDEF'); do
        (cd "$members" && ar -x "$archive" "$other")
        rust=$(nm -gUj "$members/$other" | grep -cE "$mangled" || true)
        if [ "$rust" -eq 0 ]; then
            echo "pass $name keeps $other, which holds Objective-C data, outside the prelink with no Rust symbol"
        else
            fail "$name keeps $other outside the prelink with $rust Rust symbols"
        fi
    done
    nm -guj "$archive" 2>/dev/null | grep -v ':$' | grep -v '^$' | sort -u >"$work/undefined.txt"
    foreign=$(grep -E "$mangled" "$work/undefined.txt" || true)
    if [ -z "$foreign" ]; then
        echo "pass $name leaves no Rust symbol undefined, so its Rust references resolve inside it"
    else
        fail "$name leaves Rust symbols for another library to define"
        echo "$foreign"
    fi
    local_runtime=$(nm -m "$archive" 2>/dev/null | grep -E "$runtime" | grep -c 'non-external' || true)
    global_runtime=$(nm -m "$archive" 2>/dev/null | grep -E "$runtime" | grep -v 'non-external' | grep -vc 'undefined' || true)
    if [ "$global_runtime" -eq 0 ]; then
        echo "pass $name keeps its $local_runtime Rust runtime symbols local"
    else
        fail "$name has $global_runtime global Rust runtime symbols"
    fi
}

definers() {
    map=$1
    LC_ALL=C awk -v pattern="$runtime" '
        /^# Object files:/ { section = "objects"; next }
        /^# Sections:/ { section = "" ; next }
        /^# Symbols:/ { section = "symbols"; next }
        /^# Dead Stripped Symbols:/ { section = ""; next }
        section == "objects" && match($0, /^\[ *[0-9]+\]/) {
            index_text = substr($0, 2, RLENGTH - 2)
            gsub(/ /, "", index_text)
            path = substr($0, RLENGTH + 2)
            sub(/.*\//, "", path)
            files[index_text] = path
        }
        section == "symbols" && $0 ~ pattern {
            if (match($0, /\[ *[0-9]+\]/)) {
                index_text = substr($0, RSTART + 1, RLENGTH - 2)
                gsub(/ /, "", index_text)
                name = substr($0, RSTART + RLENGTH + 1)
                if (name !~ /^FDE for|\.got$|^l_switch/) print name "\t" files[index_text]
            }
        }
    ' "$map" >"$work/definers.txt"
    sort -u "$work/definers.txt"
}

for target in aarch64-apple-ios aarch64-apple-ios-sim; do
    echo "== $target"
    library "core ($target)" "$work/$target/core-static/libCRorkMarkdown.a" "$work/core-exports.txt"
    library "rork-stream prelinked ($target)" "$work/$target/stream-static/librork_stream.a" "$work/stream-exports.txt"
done

runtime_from() {
    if awk -F '\t' -v member="$2" '$1 == "_rust_eh_personality" && index($2, member) == 1 { found = 1 } END { exit !found }' "$1"; then
        echo "pass $3 defines its own _rust_eh_personality in $2"
    else
        fail "$3 has no _rust_eh_personality from $2"
    fi
}

for app in PrelinkedCore PrelinkedBoth; do
    map="$apps/$app.linkmap.txt"
    if [ ! -f "$map" ]; then
        fail "$app has no link map at $map. Run scripts/build-apps.sh $variant iphoneos first."
        continue
    fi
    echo "== $app link map, the Rust runtime symbols and the object that defines each"
    definers "$map" >"$work/$app-runtime.txt"
    cat "$work/$app-runtime.txt"
    runtime_from "$work/$app-runtime.txt" "libCRorkMarkdown.a(prelinked.o)" "$app's core"
    case $app in
    PrelinkedCore) runtime_from "$work/$app-runtime.txt" "librork_stream.a(rork_stream_ffi-" "$app's rork-stream" ;;
    PrelinkedBoth) runtime_from "$work/$app-runtime.txt" "librork_stream.a(prelinked.o)" "$app's rork-stream" ;;
    esac
done

if [ "$failures" -ne 0 ]; then
    echo "$failures checks failed"
    exit 1
fi
echo "every symbol check passed"
