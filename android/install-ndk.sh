#!/bin/sh
set -eu

root=$(CDPATH= cd -- "$(dirname "$0")" && pwd)
cd "$root"
version=$(sed -n 's/^ndk = "\(.*\)"$/\1/p' gradle/libs.versions.toml)
sdk=$(sed -n 's/^sdk\.dir=//p' local.properties 2> /dev/null || true)
sdk=${sdk:-${ANDROID_HOME-}}
if [ -z "$sdk" ]; then
    echo "Name the folder of the Android SDK as sdk.dir in android/local.properties, or in ANDROID_HOME." >&2
    exit 1
fi
if [ -f "$sdk/ndk/$version/source.properties" ]; then
    exit 0
fi
manager=$sdk/cmdline-tools/latest/bin/sdkmanager
if [ ! -x "$manager" ]; then
    echo "The Android library needs NDK $version. Install it with the SDK Manager of Android Studio, or install the SDK's command-line tools in $sdk and run this again." >&2
    exit 1
fi
"$manager" --sdk_root="$sdk" "ndk;$version"
