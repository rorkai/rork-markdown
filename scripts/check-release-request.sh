#!/usr/bin/env bash
set -euo pipefail

version=$1
"$(dirname "$0")/check-version.sh" "$version"
if [ "$GITHUB_REF" != refs/heads/main ]; then
  echo "A release starts from main, not from $GITHUB_REF." >&2
  exit 1
fi
conclusion=$(gh api "repos/$GITHUB_REPOSITORY/actions/workflows/ci.yml/runs?head_sha=$GITHUB_SHA&event=push" \
  --jq '.workflow_runs[0].conclusion // "missing"')
if [ "$conclusion" != success ]; then
  echo "The CI run of $GITHUB_SHA on main is $conclusion. Start the release once it has passed." >&2
  exit 1
fi
tag=$(git ls-remote --tags origin "refs/tags/$version")
if [ -n "$tag" ]; then
  echo "The tag $version exists already. docs/Packaging.md says how to finish a release that failed." >&2
  exit 1
fi
