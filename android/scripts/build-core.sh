#!/bin/sh
set -eu

if [ "$#" -lt 5 ]; then
    echo "usage: build-core.sh <NDK> <minimum API level> <folder of the build> <folder of the libraries> <ABI>..." >&2
    exit 2
fi
ndk=$1
minimum=$2
build=$3
libraries=$4
shift 4
abis=$*
root=$(CDPATH= cd -- "$(dirname "$0")/../.." && pwd)
cd "$root"
. scripts/machine-paths.sh

separator=$(printf '\037')
newline='
'
flags=
add_flag() {
    flags=${flags:+$flags$separator}$1
}
remap() {
    saved_ifs=$IFS
    IFS=$newline
    set -f
    for path in $1; do
        add_flag "--remap-path-prefix=$path=$2"
    done
    set +f
    IFS=$saved_ifs
}
remap "$cargo_home_paths" /cargo
remap "$root_paths" .
remap "$(spellings "$(rustc --print sysroot)/lib/rustlib/src/rust")" "/rustc/$(rustc -vV | sed -n 's/^commit-hash: //p')"
add_flag -Cstrip=symbols
add_flag -Clink-arg=-Wl,-soname,librork_markdown.so
add_flag -Clink-arg=-Wl,-z,defs
add_flag -Clink-arg=-Wl,--build-id=sha1
add_flag -Clink-arg=-Wl,--pack-dyn-relocs=android

target_of() {
    case "$1" in
        arm64-v8a) echo aarch64-linux-android ;;
        armeabi-v7a) echo armv7-linux-androideabi ;;
        x86_64) echo x86_64-linux-android ;;
        *)
            echo "There is no Rust target for the ABI \"$1\"." >&2
            return 1
            ;;
    esac
}

set -- "$ndk"/toolchains/llvm/prebuilt/*/bin
linkers=$1
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$linkers/aarch64-linux-android$minimum-clang"
export CARGO_TARGET_ARMV7_LINUX_ANDROIDEABI_LINKER="$linkers/armv7a-linux-androideabi$minimum-clang"
export CARGO_TARGET_X86_64_LINUX_ANDROID_LINKER="$linkers/x86_64-linux-android$minimum-clang"
set --
for abi in $abis; do
    target=$(target_of "$abi")
    set -- "$@" --target "$target"
done
LLD_VERSION=LLD CARGO_PROFILE_RELEASE_OPT_LEVEL=2 CARGO_ENCODED_RUSTFLAGS=$flags \
    cargo build --locked --release --package rork-markdown-android \
    "$@" --target-dir "$build" \
    --config 'profile.release.package.rork-markdown-math.opt-level="s"'

for abi in $abis; do
    mkdir -p "$libraries/$abi"
    cp "$build/$(target_of "$abi")/release/librork_markdown.so" "$libraries/$abi/"
done
