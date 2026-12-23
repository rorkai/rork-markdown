#!/usr/bin/env bash
set -euo pipefail

number='(0|[1-9][0-9]*)'
if ! [[ ${1-} =~ ^$number\.$number\.$number(-beta\.[1-9][0-9]*)?$ ]]; then
  echo "A release version looks like 0.1.0 or 0.1.0-beta.1." >&2
  exit 2
fi
