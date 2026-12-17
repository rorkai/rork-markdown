#!/usr/bin/env bash
set -euo pipefail

xcrun xcresulttool get log --type build --path "$1" --compact |
  jq -r '
    "Xcode build started at \(.startTime | floor | todate) and took \(.duration | round)s",
    (.. | objects | select(.commandInvocationDetails?.commandDetails? // "" | startswith("SwiftCompile "))
     | select(.duration >= 1)
     | "\(.duration | round)s  \(.commandInvocationDetails.commandDetails | split("\n")[0] | split("(in target ") | last | split(" from project ")[0])")
  '
