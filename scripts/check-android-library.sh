#!/bin/sh
set -eu
unset GREP_OPTIONS GREP_COLOR GREP_COLORS UNZIP UNZIPOPT
export LC_ALL=C

archive=$1
largest_size=3700000
root=$(CDPATH= cd -- "$(dirname "$0")/.." && pwd)
cd "$root"
tools="$(rustc --print sysroot)/lib/rustlib/$(rustc --print host-tuple)/bin"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
unzip -q "$archive" -d "$work" < /dev/null

fail() {
    echo "$1" >&2
    exit 1
}

libraries=$(cd "$work/jni" && find . -type f | sed 's|^\./||' | sort | paste -s -d ' ' -)
[ "$libraries" = "arm64-v8a/librork_markdown.so armeabi-v7a/librork_markdown.so x86_64/librork_markdown.so" ] ||
    fail "The AAR holds other libraries than one for each of arm64-v8a, armeabi-v7a and x86_64. It holds $libraries."

for file in LICENSE NOTICE; do
    cmp -s "$file" "$work/assets/com.rork.markdown/$file" ||
        fail "The assets of the AAR hold no copy of $file, which has to come with the library and the code in it."
done

for processor in arm64-v8a armeabi-v7a x86_64; do
    library="$work/jni/$processor/librork_markdown.so"
    case $processor in
    arm64-v8a) machine=EM_AARCH64 ;;
    armeabi-v7a) machine=EM_ARM ;;
    x86_64) machine=EM_X86_64 ;;
    esac
    "$tools/llvm-readobj" --file-headers "$library" | grep -q "Machine: $machine " ||
        fail "The $processor library is built for another processor."
    exports=$("$tools/llvm-nm" --dynamic --defined-only --format=just-symbols "$library")
    [ "$exports" = JNI_OnLoad ] ||
        fail "The $processor library exports other symbols than JNI_OnLoad. It exports $(echo $exports | cut -c 1-300)."
    needed=$("$tools/llvm-readobj" --needed-libs "$library" | sed -n 's/^  //p' | sort | paste -s -d ' ' -)
    [ -n "$needed" ] || fail "The $processor library names no library of the system that it needs."
    for name in $needed; do
        case $name in
        libandroid.so | libc.so | libdl.so | libm.so) ;;
        *) fail "The $processor library needs $name, which is not a library of the NDK that it may use." ;;
        esac
    done
    size=$(wc -c < "$library" | tr -d ' ')
    echo "$processor: $size bytes, SHA-256 $(shasum -a 256 "$library" | cut -d ' ' -f 1)"
    [ "$processor" = armeabi-v7a ] && continue
    "$tools/llvm-readobj" --program-headers "$library" |
        awk '/Type: PT_LOAD/ { load = 1; loads++ } /Alignment:/ { if (load && $2 < 16384) small = 1; load = 0 } END { exit small || !loads }' ||
        fail "The $processor library has a segment that does not start on a page of 16 KB, so it cannot load on a device with such pages."
done

size=$(wc -c < "$work/jni/arm64-v8a/librork_markdown.so" | tr -d ' ')
[ "$size" -le "$largest_size" ] ||
    fail "The arm64-v8a library has $size bytes and may have at most $largest_size."
