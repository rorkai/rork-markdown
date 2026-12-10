#!/bin/sh
set -eu

here=$(cd "$(dirname "$0")/.." && pwd)
root=$(cd "$here/../.." && pwd)
build="$root/.build/packaging"
variant=${1:-plain}
. "$here/scripts/variant.sh"
case $variant in
plain)
    features=
    panic=unwind
    ;;
injection)
    features=--features=panic-injection
    panic=unwind
    ;;
abort)
    features=
    panic=abort
    ;;
esac

stream="$build/rork-stream"
release="$stream/release/CRorkStream.xcframework"
if [ ! -d "$release" ] || [ ! -d "$stream/source/.git" ]; then
    echo "The rork-stream release is missing. Run scripts/fetch-rork-stream.sh first." >&2
    exit 1
fi

minimum=26.0
targets="aarch64-apple-ios aarch64-apple-ios-sim"
header="$root/crates/rork-markdown-ffi/include/rork_markdown.h"
out="$build/frameworks/$variant"
work="$build/work/$variant"
packages="$build/packages/$variant"
target_dir="$build/target/$variant"
toolchain=$(dirname "$(dirname "$(xcrun --find swiftc)")")
export IPHONEOS_DEPLOYMENT_TARGET=$minimum
export CARGO_PROFILE_RELEASE_PANIC=$panic

rm -rf "$out" "$work" "$packages"
mkdir -p "$out" "$work" "$packages"

slice() {
    case $1 in
    aarch64-apple-ios) echo ios-arm64 ;;
    *) echo ios-arm64-simulator ;;
    esac
}

platform() {
    case $1 in
    aarch64-apple-ios) echo ios ;;
    *) echo ios-simulator ;;
    esac
}

sdk() {
    case $1 in
    aarch64-apple-ios) echo iphoneos ;;
    *) echo iphonesimulator ;;
    esac
}

bundle_platform() {
    case $1 in
    aarch64-apple-ios) echo iPhoneOS ;;
    *) echo iPhoneSimulator ;;
    esac
}

triple() {
    case $1 in
    aarch64-apple-ios) echo "arm64-apple-ios$minimum" ;;
    *) echo "arm64-apple-ios$minimum-simulator" ;;
    esac
}

exports() {
    grep -oE "$2[a-z_]+\(" "$1" | tr -d '(' | sort -u | sed 's/^/_/'
}

member() {
    members=$(mktemp -d "$work/members.XXXXXX")
    name=$(ar -t "$1" | grep "^$2-" | head -n 1)
    (cd "$members" && ar -x "$1" "$name")
    echo "$members/$name"
}

objc_members() {
    nm -m "$1" 2>/dev/null | awk '/^[^ ].*\.o:$/ { name = $0; sub(/:$/, "", name); next } /__objc_|__swift5/ { print name }' |
        sort -u
}

prelink() {
    inputs=$(mktemp -d "$work/prelink.XXXXXX")
    cp "$1" "$inputs/input.a"
    kept=$(objc_members "$1")
    for name in $kept; do
        (cd "$inputs" && ar -x input.a "$name" && ar -d input.a "$name")
    done
    xcrun ranlib "$inputs/input.a" 2>/dev/null
    xcrun ld -r -arch arm64 -platform_version "$(platform "$4")" "$minimum" "$minimum" \
        -exported_symbols_list "$3" "$(member "$1" "$2")" "$inputs/input.a" -o "$inputs/prelinked.o"
    libtool -static -no_warning_for_no_symbols -o "$5" "$inputs/prelinked.o" \
        $(for name in $kept; do echo "$inputs/$name"; done)
}

module() {
    mkdir -p "$1/$2"
    cp "$3" "$1/$2/"
    printf 'module %s {\n    header "%s"\n    export *\n}\n' "$2" "$(basename "$3")" >"$1/$2/module.modulemap"
}

framework() {
    bundle="$5/$2.framework"
    mkdir -p "$bundle/Headers" "$bundle/Modules"
    cp "$1" "$bundle/$2"
    install_name_tool -id "@rpath/$2.framework/$2" "$bundle/$2"
    cp "$3" "$bundle/Headers/"
    printf 'framework module %s {\n    header "%s"\n    export *\n}\n' "$2" "$(basename "$3")" \
        >"$bundle/Modules/module.modulemap"
    plist="$bundle/Info.plist"
    plutil -create xml1 "$plist"
    plutil -insert CFBundleDevelopmentRegion -string en "$plist"
    plutil -insert CFBundleExecutable -string "$2" "$plist"
    plutil -insert CFBundleIdentifier -string "dev.rorkmarkdown.packaging.$(echo "$2" | tr '[:upper:]' '[:lower:]')" "$plist"
    plutil -insert CFBundleInfoDictionaryVersion -string 6.0 "$plist"
    plutil -insert CFBundleName -string "$2" "$plist"
    plutil -insert CFBundlePackageType -string FMWK "$plist"
    plutil -insert CFBundleShortVersionString -string 0.1 "$plist"
    plutil -insert CFBundleVersion -string 1 "$plist"
    plutil -insert MinimumOSVersion -string "$minimum" "$plist"
    plutil -insert CFBundleSupportedPlatforms -array "$plist"
    plutil -insert CFBundleSupportedPlatforms.0 -string "$(bundle_platform "$4")" "$plist"
}

stream_copy() {
    copy="$packages/$1/rork-stream"
    mkdir -p "$copy/build"
    cp -R "$stream/source/Package.swift" "$stream/source/Sources" "$stream/source/LICENSE" "$copy/"
    cp -R "$2" "$copy/build/CRorkStream.xcframework"
}

exports "$header" rmd_ >"$work/core-exports.txt"
exports "$release/ios-arm64/Headers/CRorkStream/rork_stream.h" rork_stream_ >"$work/stream-exports.txt"
module "$work/headers/core" CRorkMarkdown "$header"

static_core=
dynamic_core=
static_stream=
dynamic_stream=
for target in $targets; do
    dir="$work/$target"
    mkdir -p "$dir/core-static" "$dir/stream-static" "$dir/frameworks"
    cargo build --manifest-path "$root/Cargo.toml" --locked --release -p rork-markdown-stub $features \
        --target "$target" --target-dir "$target_dir"
    cargo rustc --manifest-path "$root/Cargo.toml" --locked --release -p rork-markdown-stub $features \
        --target "$target" --target-dir "$target_dir" --crate-type cdylib
    built="$target_dir/$target/release"
    stream_archive="$release/$(slice "$target")/librork_stream.a"

    prelink "$built/librork_markdown_stub.a" rork_markdown_stub "$work/core-exports.txt" "$target" \
        "$dir/core-static/libCRorkMarkdown.a"
    prelink "$stream_archive" rork_stream_ffi "$work/stream-exports.txt" "$target" \
        "$dir/stream-static/librork_stream.a"

    sdk_path=$(xcrun --sdk "$(sdk "$target")" --show-sdk-path)
    xcrun --sdk "$(sdk "$target")" clang -target "$(triple "$target")" -dynamiclib -o "$dir/CRorkStream" \
        "$(member "$stream_archive" rork_stream_ffi)" "$stream_archive" \
        -Wl,-exported_symbols_list,"$work/stream-exports.txt" -install_name @rpath/CRorkStream.framework/CRorkStream -Wl,-dead_strip \
        -framework Security -framework CoreFoundation \
        -L "$sdk_path/usr/lib/swift" -L "$toolchain/lib/swift/$(sdk "$target")"
    framework "$built/librork_markdown_stub.dylib" CRorkMarkdown "$header" "$target" "$dir/frameworks"
    framework "$dir/CRorkStream" CRorkStream "$release/ios-arm64/Headers/CRorkStream/rork_stream.h" \
        "$target" "$dir/frameworks"

    static_core="$static_core -library $dir/core-static/libCRorkMarkdown.a -headers $work/headers/core"
    static_stream="$static_stream -library $dir/stream-static/librork_stream.a -headers $release/$(slice "$target")/Headers"
    dynamic_core="$dynamic_core -framework $dir/frameworks/CRorkMarkdown.framework"
    dynamic_stream="$dynamic_stream -framework $dir/frameworks/CRorkStream.framework"
done

xcodebuild -create-xcframework $static_core -output "$out/static/CRorkMarkdown.xcframework" >/dev/null
xcodebuild -create-xcframework $dynamic_core -output "$out/dynamic/CRorkMarkdown.xcframework" >/dev/null
xcodebuild -create-xcframework $static_stream -output "$work/stream-prelinked/CRorkStream.xcframework" >/dev/null
xcodebuild -create-xcframework $dynamic_stream -output "$work/stream-dynamic/CRorkStream.xcframework" >/dev/null
stream_copy PrelinkedBoth "$work/stream-prelinked/CRorkStream.xcframework"
stream_copy Dynamic "$work/stream-dynamic/CRorkStream.xcframework"

echo "built the $variant frameworks in $out and the rork-stream copies in $packages"
