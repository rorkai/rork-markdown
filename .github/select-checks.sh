#!/usr/bin/env bash
set -euo pipefail

swift=false
android=false
rust=false
ios=false
if [[ $GITHUB_EVENT_NAME == pull_request ]]; then
  BEFORE=HEAD^1
fi
if git rev-parse --verify --quiet "$BEFORE^{commit}"; then
  git diff --name-only --no-renames -z "$BEFORE" HEAD > "$RUNNER_TEMP/paths"
  while IFS= read -r -d '' file; do
    case "$file" in
      docs/*|.typos.toml|.swift-format|README.md|ios/README.md|CONTRIBUTING.md|SECURITY.md|AGENTS.md|CLAUDE.md) ;;
      android/*) android=true ;;
      ios/*|.github/codeql/*|Package.swift) ios=true; swift=true ;;
      crates/*|LICENSE|NOTICE|Cargo.*|.cargo/*|rust-toolchain.toml) android=true; rust=true; ios=true ;;
      xtask/*|clippy.toml) rust=true ;;
      fixtures/patches/*) android=true; rust=true ;;
      fixtures/documents/*|fixtures/short-documents/*) android=true; rust=true; ios=true ;;
      fixtures/*) rust=true; ios=true ;;
      *) android=true; rust=true; ios=true ;;
    esac
  done < "$RUNNER_TEMP/paths"
else
  swift=true
  android=true
  rust=true
  ios=true
fi
printf 'android=%s\nrust=%s\nios=%s\n' "$android" "$rust" "$ios" >> "$GITHUB_OUTPUT"
printf 'swift=%s\n' "$swift" >> "$GITHUB_OUTPUT"
