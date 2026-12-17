#!/usr/bin/env bash
set -euo pipefail

docs_only=false
android=false
rust=false
ios=false
if [[ $GITHUB_EVENT_NAME == pull_request ]]; then
  BEFORE=HEAD^1
fi
if git rev-parse --verify --quiet "$BEFORE^{commit}"; then
  git diff --name-only --no-renames -z "$BEFORE" HEAD > "$RUNNER_TEMP/paths"
  if [[ -s $RUNNER_TEMP/paths ]]; then
    docs_only=true
  fi
  while IFS= read -r -d '' file; do
    case "$file" in
      docs/*.md|README.md|CONTRIBUTING.md|SECURITY.md|AGENTS.md|CLAUDE.md) continue ;;
    esac
    docs_only=false
    case "$file" in
      .typos.toml|.swift-format) ;;
      android/*) android=true ;;
      ios/*|Package.swift) ios=true ;;
      crates/*|LICENSE|NOTICE|Cargo.*|.cargo/*|rust-toolchain.toml) rust=true; ios=true ;;
      xtask/*|clippy.toml) rust=true ;;
      fixtures/patches/*) android=true; rust=true; ios=true ;;
      fixtures/*) rust=true; ios=true ;;
      *) android=true; rust=true; ios=true ;;
    esac
  done < "$RUNNER_TEMP/paths"
else
  android=true
  rust=true
  ios=true
fi
printf 'android=%s\nrust=%s\nios=%s\n' "$android" "$rust" "$ios" >> "$GITHUB_OUTPUT"
printf 'docs_only=%s\n' "$docs_only" >> "$GITHUB_OUTPUT"
