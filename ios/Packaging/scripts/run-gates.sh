#!/bin/sh
set -eu

here=$(cd "$(dirname "$0")/.." && pwd)
build=$(cd "$here/../.." && pwd)/.build/packaging
if [ $# -lt 4 ]; then
    echo "usage: run-gates.sh <variant> <simulator|device> <udid or device id> <gate|panics|bench> [sender URL] [runs]" >&2
    exit 2
fi
variant=$1
. "$here/scripts/variant.sh"
kind=$2
target=$3
mode=$4
sender=${5:-http://127.0.0.1:8080/offer}
runs=${6:-1}
prefix=${TUIST_BUNDLE_PREFIX:-dev.rorkmarkdown.packaging}

case $kind in
simulator) sdk=iphonesimulator ;;
device) sdk=iphoneos ;;
*)
    echo "The kind is $kind. Use simulator or device." >&2
    exit 2
    ;;
esac

case $mode in
gate) apps="PrelinkedCore PrelinkedBoth Dynamic" ;;
panics | bench) apps="PrelinkedCore PrelinkedBoth Dynamic" ;;
*)
    echo "The mode is $mode. Use gate, panics or bench." >&2
    exit 2
    ;;
esac
apps=${APPS:-$apps}

results="$build/results/$variant"
mkdir -p "$results"
raw="$results/$mode-$kind.txt"
: >"$raw"

bundle() {
    echo "$prefix.$(echo "$1" | tr '[:upper:]' '[:lower:]')"
}

run() {
    case $kind in
    simulator)
        xcrun simctl launch --console-pty --terminate-running-process "$target" "$(bundle "$1")" \
            -mode "$mode" -sender "$sender" -seconds 30
        ;;
    device)
        xcrun devicectl device process launch --device "$target" --terminate-existing --console \
            "$(bundle "$1")" -mode "$mode" -sender "$sender" -seconds 30 2>/dev/null
        ;;
    esac | tr -d '\r' | grep -E '^(GATE|PANICS?|BENCH) '
}

for app in $apps; do
    if [ ! -d "$build/apps/$variant/$sdk/$app.app" ]; then
        echo "$app has no $variant build for $sdk. Run scripts/build-apps.sh $variant $sdk first." >&2
        exit 1
    fi
    case $kind in
    simulator) xcrun simctl install "$target" "$build/apps/$variant/$sdk/$app.app" ;;
    device) xcrun devicectl device install app --device "$target" "$build/apps/$variant/$sdk/$app.app" >/dev/null ;;
    esac
done

passed() {
    case $mode in
    gate) echo "$1" | grep -qE "^GATE app=$2 panic=recovered session=created stream=ok frames=150 " ;;
    panics)
        echo "$1" | awk -v app="$2" '
            $1 == "PANICS" && $2 == "app=" app { split($3, count, "[=/]"); ok = count[1] == "passed" && count[2] > 0 && count[2] == count[3] }
            END { exit !ok }
        '
        ;;
    bench) echo "$1" | grep -qE "^BENCH app=$2 batches=[0-9]+ crossing_ns_p50=" ;;
    esac
}

failures=0
round=1
while [ "$round" -le "$runs" ]; do
    for app in $apps; do
        output=$(run "$app" || true)
        if [ -n "$output" ]; then
            echo "$output" | sed "s/^/run=$round /" | tee -a "$raw"
        fi
        if ! passed "$(echo "$output" | tail -n 1)" "$app"; then
            echo "FAIL run=$round app=$app did not pass $mode" | tee -a "$raw"
            failures=$((failures + 1))
        fi
    done
    round=$((round + 1))
done

if [ "$failures" -ne 0 ]; then
    echo "$failures of $((runs * $(echo "$apps" | wc -w))) $mode runs failed" >&2
    exit 1
fi
