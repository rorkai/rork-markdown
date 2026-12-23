#!/usr/bin/env bash
set -euo pipefail

scripts=$(cd "$(dirname "$0")" && pwd)
version=$1
archive=$2
built_checksum=$3
"$scripts/check-version.sh" "$version"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
name=CRorkMarkdown.xcframework.zip
prerelease=false
case $version in *-*) prerelease=true ;; esac

gh api --paginate "repos/$GITHUB_REPOSITORY/releases" --jq '.[]' \
  | jq -r --arg version "$version" 'select(.tag_name == $version) | "\(.draft) \(.id) \(.author.login)"' > "$work/releases"
if grep -q '^false ' "$work/releases"; then
  echo "$version is published already." >&2
  exit 1
fi
if grep -qv ' github-actions\[bot\]$' "$work/releases"; then
  echo "Somebody made a draft release of $version by hand. Delete it or give it another tag first." >&2
  exit 1
fi

tag=$(git ls-remote --tags origin "refs/tags/$version" | cut -f 1)
if [ -n "$tag" ]; then
  git fetch --quiet origin "refs/tags/$version:refs/tags/$version"
  if [ "$(git rev-parse "$version^{commit}^")" != "$(git rev-parse HEAD)" ]; then
    echo "The tag $version belongs to a release of another commit. Publish the next version instead." >&2
    exit 1
  fi
  release=$(sed -n '1s/^true \([0-9]*\) .*/\1/p' "$work/releases")
  if [ -n "$release" ]; then
    asset=$(gh api "repos/$GITHUB_REPOSITORY/releases/$release/assets" \
      --jq ".[] | select(.name == \"$name\") | .id")
    [ -z "$asset" ] || gh api --header "Accept: application/octet-stream" \
      "repos/$GITHUB_REPOSITORY/releases/assets/$asset" > "$work/$name"
  fi
  checksum=$(git show "$version:Package.swift" | sed -n 's/^ *checksum: "\([0-9a-f]*\)"$/\1/p')
  if [ ! -f "$work/$name" ] || [ "$(shasum -a 256 "$work/$name" | cut -d ' ' -f 1)" != "$checksum" ]; then
    echo "The tag $version is there, but no draft holds the zip that its manifest names. Publish the next version instead." >&2
    exit 1
  fi
else
  echo "$built_checksum  $archive" | shasum -a 256 --check --quiet
  sed -n 's/^true \([0-9]*\) .*/\1/p' "$work/releases" | while read -r draft; do
    gh api --method DELETE "repos/$GITHUB_REPOSITORY/releases/$draft"
  done
  gh api "repos/$GITHUB_REPOSITORY/releases/generate-notes" --field tag_name="$version" \
    --field target_commitish="$(git rev-parse HEAD)" --jq .body > "$work/notes.md"
  if ! grep -q '^\* ' "$work/notes.md"; then
    echo "GitHub lists no change for the release notes of $version, so there is nothing to release." >&2
    exit 1
  fi
  cp "$archive" "$work/$name"
  gh release create "$version" "$work/$name" --draft --prerelease="$prerelease" --title "$version" \
    --notes-file "$work/notes.md" --target "$(git rev-parse HEAD)"
  release=$(gh api --paginate "repos/$GITHUB_REPOSITORY/releases" --jq '.[]' \
    | jq -r --arg version "$version" 'select(.tag_name == $version and .draft) | .id')
  if ! [[ $release =~ ^[0-9]+$ ]]; then
    echo "GitHub does not list the new draft of $version yet. Run the job again." >&2
    exit 1
  fi
  "$scripts/tag-release.sh" "$version" "$work/$name"
  git push --quiet origin "refs/tags/$version"
fi

gh api --method PATCH "repos/$GITHUB_REPOSITORY/releases/$release" --field draft=false --jq .html_url
curl --fail --silent --show-error --location --retry 5 --retry-all-errors --output "$work/published.zip" \
  "https://github.com/$GITHUB_REPOSITORY/releases/download/$version/$name"
cmp "$work/$name" "$work/published.zip"
echo "Published $version."
