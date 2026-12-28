#!/bin/sh
set -eu
unset GREP_OPTIONS GREP_COLOR GREP_COLORS

root=$(CDPATH= cd -- "$(dirname "$0")/../../.." && pwd)
build=.build/xcframework
header=crates/rork-markdown-ffi/include/rork_markdown.h
minimum=26.0
targets="aarch64-apple-ios aarch64-apple-ios-sim x86_64-apple-ios aarch64-apple-ios-macabi x86_64-apple-ios-macabi"
declared_call='^_(f?getattrlist|getattrlist(at|bulk)|[fl]?stat|fstatat|f?statv?fs|mach_absolute_time)(\$.*)?$'
rust_symbol='^__ZN.*17h[0-9a-f]{16}E$|^__R[A-Z]|rust_|__rdl_|__rg_'

cd "$root"
sysroot=$(rustc --print sysroot)
objcopy="$sysroot/lib/rustlib/$(rustc --print host-tuple)/bin/llvm-objcopy"
rm -rf "$build/CRorkMarkdown.xcframework" "$build/headers" "$build/slices"
mkdir -p "$build/headers/CRorkMarkdown" "$build/slices/simulator" "$build/slices/catalyst"
cp "$header" ios/Sources/CRorkMarkdown/module.modulemap "$build/headers/CRorkMarkdown/"
exports="$build/exports.txt"
grep -E '^[A-Za-z].*[ *]rmd_[a-z0-9_]+\(' "$header" | sed -E 's/^.*[ *](rmd_[a-z0-9_]+)\(.*$/_\1/' | sort -u > "$exports"
count=$(wc -l < "$exports" | tr -d ' ')

. scripts/machine-paths.sh
standard_library_roots=$(spellings "$sysroot/lib/rustlib/src/rust")
rustc_commit=$(rustc -vV | sed -n 's/^commit-hash: //p')
metadata=$(cargo metadata --quiet --locked --format-version 1 $(for target in $targets; do echo "--filter-platform $target"; done))
if printf '%s' "$metadata" | grep -Eq '"(manifest_path|workspace_root)":"[^"]*\\'; then
    echo "cargo metadata gives a package path with a character that JSON escapes, which this script cannot read." >&2
    exit 1
fi
workspace_root=$(printf '%s' "$metadata" | grep -o '"workspace_root":"[^"]*"' | sed 's#^"workspace_root":"##; s#"$##')
package_roots=$(printf '%s' "$metadata" | grep -o '"manifest_path":"[^"]*"' | sed 's#^"manifest_path":"##; s#/Cargo.toml"$##' | sort -u)
separator=$(printf '\037')
newline='
'
saved_ifs=$IFS
if [ -n "${CARGO_ENCODED_RUSTFLAGS+set}" ]; then
    flags=$CARGO_ENCODED_RUSTFLAGS
else
    flags=
    IFS=' '
    set -f
    for flag in ${RUSTFLAGS-}; do
        while :; do
            case $flag in
            [[:space:]]*) flag=${flag#?} ;;
            *[[:space:]]) flag=${flag%?} ;;
            *) break ;;
            esac
        done
        [ -z "$flag" ] || flags=${flags:+$flags$separator}$flag
    done
    set +f
fi
IFS=$newline
set -f
for path in $root_paths $workspace_root; do
    flags=${flags:+$flags$separator}--remap-path-prefix=$path=.
done
dependency_roots=
for path in $package_roots; do
    case $path in
    "$workspace_root" | "$workspace_root"/*) ;;
    *)
        dependency_roots=$dependency_roots$path$newline
        flags=${flags:+$flags$separator}--remap-path-prefix=$path=/cargo/deps/$(printf '%s' "${path##*/}" | tr = _)
        ;;
    esac
done
for path in $standard_library_roots; do
    flags=${flags:+$flags$separator}--remap-path-prefix=$path=/rustc/$rustc_commit
done
set +f
IFS=$saved_ifs

IPHONEOS_DEPLOYMENT_TARGET=$minimum CARGO_ENCODED_RUSTFLAGS=$flags \
    cargo build --quiet --locked --release --package rork-markdown-ffi \
    $(for target in $targets; do echo "--target $target"; done) --target-dir "$build/target"

for target in $targets; do
    case $target in
    aarch64-apple-ios) arch=arm64 platform=ios sdk=iphoneos ;;
    aarch64-apple-ios-sim) arch=arm64 platform=ios-simulator sdk=iphonesimulator ;;
    x86_64-apple-ios) arch=x86_64 platform=ios-simulator sdk=iphonesimulator ;;
    aarch64-apple-ios-macabi) arch=arm64 platform=mac-catalyst sdk=macosx ;;
    x86_64-apple-ios-macabi) arch=x86_64 platform=mac-catalyst sdk=macosx ;;
    esac
    slice="$build/slices/$target"
    library="$slice/librork_markdown.a"
    mkdir -p "$slice"
    IPHONEOS_DEPLOYMENT_TARGET=$minimum rustc --edition 2024 --crate-type lib --emit obj -C opt-level=s \
        --target "$target" -o "$slice/fstat.o" ios/Sources/CRorkMarkdown/fstat.rs
    xcrun ld -r -S -arch "$arch" -platform_version "$platform" "$minimum" "$(xcrun --sdk "$sdk" --show-sdk-version)" \
        -exported_symbols_list "$exports" $(sed 's/^/-u /' "$exports") \
        "$slice/fstat.o" "$build/target/$target/release/librork_markdown_ffi.a" -o "$slice/rork_markdown.o"
    "$objcopy" --wildcard --remove-section='__LLVM,*' "$slice/rork_markdown.o"
    libtool -static -o "$library" "$slice/rork_markdown.o"
    otool -l "$library" > "$slice/load-commands.txt"
    if grep -Eq '^ *segname __LLVM$' "$slice/load-commands.txt"; then
        echo "The $target library still holds an __LLVM section, whose bitcode the nm of Xcode cannot read when a newer LLVM wrote it." >&2
        exit 1
    fi

    nm -gUj "$library" > "$slice/globals.txt"
    nm -guj "$library" > "$slice/undefined.txt"
    sed '/:$/d;/^$/d' "$slice/globals.txt" | sort -u > "$slice/defined.txt"
    if ! cmp -s "$exports" "$slice/defined.txt"; then
        echo "The $target library defines other global symbols than the $count functions in $header." >&2
        diff "$exports" "$slice/defined.txt" | head -n 20 >&2
        exit 1
    fi
    if grep -E "$rust_symbol" "$slice/undefined.txt" > "$slice/rust.txt"; then
        echo "The $target library leaves these Rust symbols for another library to define." >&2
        head -n 20 "$slice/rust.txt" >&2
        exit 1
    fi
    if grep -E "$declared_call" "$slice/undefined.txt" > "$slice/declared.txt"; then
        echo "The $target library calls these functions, which an app has to give a reason for in its privacy manifest." >&2
        cat "$slice/declared.txt" >&2
        exit 1
    fi
done

lipo -create "$build/slices/aarch64-apple-ios-sim/librork_markdown.a" "$build/slices/x86_64-apple-ios/librork_markdown.a" \
    -output "$build/slices/simulator/librork_markdown.a"
lipo -create "$build/slices/aarch64-apple-ios-macabi/librork_markdown.a" \
    "$build/slices/x86_64-apple-ios-macabi/librork_markdown.a" -output "$build/slices/catalyst/librork_markdown.a"
xcodebuild -create-xcframework \
    -library "$build/slices/aarch64-apple-ios/librork_markdown.a" -headers "$build/headers" \
    -library "$build/slices/simulator/librork_markdown.a" -headers "$build/headers" \
    -library "$build/slices/catalyst/librork_markdown.a" -headers "$build/headers" \
    -output "$build/CRorkMarkdown.xcframework" > /dev/null
cp LICENSE NOTICE "$build/CRorkMarkdown.xcframework/"
set --
IFS=$newline
set -f
for path in $workspace_root $dependency_roots $standard_library_roots; do
    set -- "$@" --prefix "$path"
done
set +f
IFS=$saved_ifs
if ! scripts/check-build-paths.sh "$@" -- "$build/CRorkMarkdown.xcframework"; then
    rm -rf "$build/CRorkMarkdown.xcframework"
    exit 1
fi
echo "Built $build/CRorkMarkdown.xcframework. Each of its libraries exports only the $count functions of the C API."
