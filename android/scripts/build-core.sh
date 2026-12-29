#!/bin/sh
set -eu

if [ "$#" -ne 4 ]; then
    echo "usage: build-core.sh <NDK> <minimum API level> <folder of the build> <folder of the libraries>" >&2
    exit 2
fi
ndk=$1
minimum=$2
build=$3
libraries=$4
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

set -- "$ndk"/toolchains/llvm/prebuilt/*/bin
linkers=$1
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$linkers/aarch64-linux-android$minimum-clang"
export CARGO_TARGET_ARMV7_LINUX_ANDROIDEABI_LINKER="$linkers/armv7a-linux-androideabi$minimum-clang"
export CARGO_TARGET_X86_64_LINUX_ANDROID_LINKER="$linkers/x86_64-linux-android$minimum-clang"
LLD_VERSION=LLD CARGO_PROFILE_RELEASE_OPT_LEVEL=2 CARGO_ENCODED_RUSTFLAGS=$flags \
    cargo build --locked --release --package rork-markdown-android \
    --target aarch64-linux-android --target armv7-linux-androideabi --target x86_64-linux-android \
    --target-dir "$build" \
    --config 'profile.release.package.rork-markdown-math.opt-level="s"'

copy() {
    mkdir -p "$libraries/$1"
    cp "$build/$2/release/librork_markdown.so" "$libraries/$1/"
}
copy arm64-v8a aarch64-linux-android
copy armeabi-v7a armv7-linux-androideabi
copy x86_64 x86_64-linux-android
