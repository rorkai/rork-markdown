#!/bin/sh
set -eu

here=$(cd "$(dirname "$0")/.." && pwd)
build=$(cd "$here/../.." && pwd)/.build/packaging
version=0.4.0
commit=19844fac022110affd6d83029a9ec856d3bbf788
checksum=9ec72f701b6de36cf1ef5375b0a781be216afecb6771f49c3e75e742fe891d10
url="https://github.com/rorkai/rork-stream/releases/download/$version/CRorkStream.xcframework.zip"
out="$build/rork-stream"

mkdir -p "$out"
curl --fail --silent --show-error --location --output "$out/CRorkStream.xcframework.zip" "$url"
actual=$(shasum -a 256 "$out/CRorkStream.xcframework.zip" | cut -d ' ' -f 1)
if [ "$actual" != "$checksum" ]; then
    echo "The rork-stream $version zip has checksum $actual, and the release lists $checksum." >&2
    exit 1
fi
rm -rf "$out/release"
mkdir -p "$out/release"
unzip -q "$out/CRorkStream.xcframework.zip" -d "$out/release"

if [ ! -d "$out/source/.git" ]; then
    git clone --quiet --branch "$version" https://github.com/rorkai/rork-stream "$out/source"
fi
head=$(git -C "$out/source" rev-parse HEAD)
if [ "$head" != "$commit" ]; then
    echo "The rork-stream checkout is at $head, and tag $version is $commit." >&2
    exit 1
fi
echo "rork-stream $version: release zip checked, source at $commit"
