#!/bin/sh
set -eu

root=$(cd "$(dirname "$0")/../.." && pwd)
shaders=ios/RorkMarkdown/Drawing/GlyphShaders.swift
output=ios/RorkMarkdown/Drawing/GlyphShaderLibraries.swift
minimum=26.0
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

cd "$root"
awk '
    /static let source = """$/ { inside = 1; next }
    inside && /^        """$/ { exit }
    inside { sub(/^        /, ""); print }
' "$shaders" > "$work/lines.metal"
printf '%s' "$(cat "$work/lines.metal")" > "$work/GlyphShaders.metal"
xcrun -sdk iphoneos metal -target "air64-apple-ios$minimum" \
    -o "$work/device.metallib" "$work/GlyphShaders.metal"
xcrun -sdk iphonesimulator metal -target "air64-apple-ios$minimum-simulator" \
    -o "$work/simulator.metallib" "$work/GlyphShaders.metal"
digest=$(shasum -a 256 "$work/GlyphShaders.metal" | cut -d ' ' -f 1)

encode() {
    base64 -i "$1" | fold -w 76 | sed 's/^/        /'
}

{
    printf 'extension GlyphShaders {\n'
    printf '    /// The SHA-256 digest of ``source`` that `make shaders` compiled the libraries below from.\n'
    printf '    ///\n'
    printf '    /// `make shaders` writes this file. Run it after you change ``source``.\n'
    printf '    package static let librarySourceDigest =\n        "%s"\n\n' "$digest"
    printf '    /// The shaders compiled for iOS devices, as a Metal library in Base64.\n'
    printf '    static let deviceLibrary = """\n'
    encode "$work/device.metallib"
    printf '        """\n\n'
    printf '    /// The shaders compiled for the iOS simulator, as a Metal library in Base64.\n'
    printf '    static let simulatorLibrary = """\n'
    encode "$work/simulator.metallib"
    printf '        """\n'
    printf '}\n'
} > "$output"
