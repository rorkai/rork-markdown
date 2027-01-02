#!/usr/bin/env bash
set -euo pipefail

version=$1
archive=$(cd "$(dirname "$2")" && pwd)/$(basename "$2")
simulator=$3
cd "$(git rev-parse --show-toplevel)"
root=$PWD
if [ -n "$(git status --porcelain)" ]; then
  echo "The check builds an app from the last commit. Commit your changes first." >&2
  exit 1
fi
work=$root/.build/release/check
rm -rf "$work"
mkdir -p "$work/home/Library/org.swift.swiftpm/configuration" "$work/home/Library/Caches/org.swift.swiftpm/artifacts"

export GIT_CONFIG_GLOBAL=/dev/null
export GIT_AUTHOR_NAME=release GIT_AUTHOR_EMAIL=release@example.com
export GIT_COMMITTER_NAME=release GIT_COMMITTER_EMAIL=release@example.com
git clone --quiet --no-tags . "$work/checkout"
(cd "$work/checkout" && "$root/scripts/tag-release.sh" "$version" "$archive")
git init --quiet --bare "$work/rork-markdown.git"
git -C "$work/checkout" push --quiet "$work/rork-markdown.git" "refs/tags/$version"

printf '{"object":[{"original":"https://github.com/rorkai/rork-markdown","mirror":"file://%s"}],"version":1}\n' \
  "$work/rork-markdown.git" > "$work/home/Library/org.swift.swiftpm/configuration/mirrors.json"
url="https://github.com/rorkai/rork-markdown/releases/download/$version/CRorkMarkdown.xcframework.zip"
cp "$archive" "$work/home/Library/Caches/org.swift.swiftpm/artifacts/${url//[^A-Za-z0-9]/_}"
cp -R ios/Checks/ReleaseCheck "$work/app"
sed -i '' "s/version = 0\.0\.0;/version = $version;/" "$work/app/ReleaseCheck.xcodeproj/project.pbxproj"

apps=(RorkMarkdownReleaseCheck RorkMarkdownScrollViewReleaseCheck)
for app in "${apps[@]}"; do
  for platform in 'iOS' 'iOS Simulator'; do
    env -i PATH=/usr/bin:/bin:/usr/sbin:/sbin TMPDIR="${TMPDIR:-/tmp}" \
      DEVELOPER_DIR="${DEVELOPER_DIR:-$(xcode-select -p)}" HOME="$work/home" CFFIXED_USER_HOME="$work/home" \
      xcodebuild build -quiet -project "$work/app/ReleaseCheck.xcodeproj" -scheme "$app" \
      -configuration Release -destination "generic/platform=$platform" -derivedDataPath "$work/xcode" \
      CODE_SIGNING_ALLOWED=NO
  done
done

packages=$work/xcode/SourcePackages
for file in LICENSE NOTICE; do
  cmp "$file" "$packages/checkouts/rork-markdown/$file"
  cmp "$file" "$packages/artifacts/rork-markdown/CRorkMarkdown/CRorkMarkdown.xcframework/$file"
done

xcrun simctl bootstatus "$simulator" -b
for app in "${apps[@]}"; do
  xcrun simctl uninstall "$simulator" "com.example.$app"
  xcrun simctl install "$simulator" "$work/xcode/Build/Products/Release-iphonesimulator/$app.app"
  xcrun simctl launch --console-pty "$simulator" "com.example.$app" > "$work/$app.txt"
  labels=$(cat "$(xcrun simctl get_app_container "$simulator" "com.example.$app" data)/tmp/release-check.txt")
  if ! grep -qx 't equals p dot n' <<< "$labels"; then
    printf '%s did not show the formula of its text. VoiceOver would read:\n%s\n' "$app" "$labels" >&2
    cat "$work/$app.txt" >&2
    exit 1
  fi
  xcrun simctl uninstall "$simulator" "com.example.$app"
done
echo "An empty app of each product builds with $version for a device and the simulator, shows Markdown text, and gets both license files."
