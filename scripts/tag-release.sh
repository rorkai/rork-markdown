#!/usr/bin/env bash
set -euo pipefail

scripts=$(cd "$(dirname "$0")" && pwd)
version=$1
archive=$2
"$scripts/check-version.sh" "$version"
cd "$(git rev-parse --show-toplevel)"
if [ -n "$(git status --porcelain)" ]; then
  echo "The checkout has changes that the release would leave out. Commit them first." >&2
  exit 1
fi

checksum=$(shasum -a 256 "$archive" | cut -d ' ' -f 1)
url="https://github.com/rorkai/rork-markdown/releases/download/$version/CRorkMarkdown.xcframework.zip"
line='            path: ".build/xcframework/CRorkMarkdown.xcframework"'
if [ "$(grep -cFx "$line" Package.swift)" != 1 ]; then
  echo "Package.swift does not name the path of the local xcframework exactly once." >&2
  exit 1
fi
install='^(\.package\(url: "https://github\.com/rorkai/rork-markdown", exact: )"[^"]*"\),$'
if [ "$(grep -cE "$install" README.md)" != 1 ]; then
  echo "README.md does not have the line that installs an exact version exactly once." >&2
  exit 1
fi
manifest=$(awk -v line="$line" -v url="$url" -v checksum="$checksum" '
  $0 != line { print; next }
  { print "            url: \"" url "\","; print "            checksum: \"" checksum "\"" }
' Package.swift)
readme=$(sed -E "s|$install|\1\"$version\"),|" README.md)
git switch --quiet --detach
printf '%s\n' "$manifest" > Package.swift
printf '%s\n' "$readme" > README.md
git commit --quiet --message "chore(release): $version" Package.swift README.md
git tag --annotate "$version" --message "$version"
echo "Tagged $(git rev-parse --short HEAD) as $version, with the checksum $checksum."
