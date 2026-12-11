#!/bin/sh
set -eu

here=$(cd "$(dirname "$0")/.." && pwd)
build=$(cd "$here/../.." && pwd)/.build/packaging
variant=${1:-plain}
. "$here/scripts/variant.sh"
sdk=${2:-iphoneos}
shift $(($# < 2 ? $# : 2))
apps=${*:-Empty StreamOnly PrelinkedCore PrelinkedBoth Dynamic}

case $sdk in
iphoneos) destination="generic/platform=iOS" ;;
iphonesimulator) destination="generic/platform=iOS Simulator" ;;
*)
    echo "The SDK is $sdk. Use iphoneos or iphonesimulator." >&2
    exit 2
    ;;
esac

if [ ! -d "$build/frameworks/$variant" ]; then
    echo "The $variant frameworks are missing. Run scripts/build-frameworks.sh $variant first." >&2
    exit 1
fi

signing="CODE_SIGNING_ALLOWED=NO"
provisioning=
if [ "$sdk" = iphoneos ] && [ -n "${DEVELOPMENT_TEAM:-}" ]; then
    signing="DEVELOPMENT_TEAM=$DEVELOPMENT_TEAM CODE_SIGN_STYLE=Automatic"
    provisioning=-allowProvisioningUpdates
fi

out="$build/apps/$variant/$sdk"
mkdir -p "$out"
cd "$here"
for app in $apps; do
    TUIST_APP=$app TUIST_VARIANT=$variant mise exec -- tuist generate --no-open >/dev/null
    derived="$build/derived/$variant/$sdk/$app"
    xcodebuild build -quiet -project Packaging.xcodeproj -scheme "$app" -configuration Release \
        -destination "$destination" -derivedDataPath "$derived" \
        -clonedSourcePackagesDirPath "$build/spm/checkouts" -packageCachePath "$build/spm/cache" \
        $provisioning $signing
    products="$derived/Build/Products/Release-$sdk"
    rm -rf "$out/$app.app"
    cp -R "$products/$app.app" "$out/"
    cp "$derived/Build/Products/LinkMaps/$app-$sdk.txt" "$out/$app.linkmap.txt"
    echo "built $out/$app.app"
done
