#!/bin/sh
set -eu

here=$(cd "$(dirname "$0")/.." && pwd)
build=$(cd "$here/../.." && pwd)/.build/packaging
if [ $# -lt 3 ]; then
    echo "usage: measure-launch.sh <variant> <simulator|device> <udid or device id> [rounds] [app...]" >&2
    exit 2
fi
variant=$1
. "$here/scripts/variant.sh"
kind=$2
target=$3
rounds=${4:-20}
shift $(($# < 4 ? $# : 4))
apps=${*:-Empty StreamOnly PrelinkedCore PrelinkedBoth Dynamic}
prefix=${TUIST_BUNDLE_PREFIX:-dev.rorkmarkdown.packaging}

case $kind in
simulator) sdk=iphonesimulator ;;
device) sdk=iphoneos ;;
*)
    echo "The kind is $kind. Use simulator or device." >&2
    exit 2
    ;;
esac

results="$build/results/$variant"
mkdir -p "$results"
raw="$results/launch-$kind.txt"
: >"$raw"

bundle() {
    echo "$prefix.$(echo "$1" | tr '[:upper:]' '[:lower:]')"
}

install() {
    path="$build/apps/$variant/$sdk/$1.app"
    case $kind in
    simulator) xcrun simctl install "$target" "$path" ;;
    device) xcrun devicectl device install app --device "$target" "$path" >/dev/null ;;
    esac
}

launch() {
    case $kind in
    simulator)
        xcrun simctl terminate "$target" "$(bundle "$1")" 2>/dev/null || true
        xcrun simctl launch --console-pty --terminate-running-process "$target" "$(bundle "$1")" -mode launch
        ;;
    device)
        xcrun devicectl device process launch --device "$target" --terminate-existing --console \
            "$(bundle "$1")" -mode launch 2>/dev/null
        ;;
    esac | tr -d '\r' | grep '^LAUNCH ' | head -n 1
}

for app in $apps; do
    install "$app"
    launch "$app" >/dev/null
done

failures=0
round=1
while [ "$round" -le "$rounds" ]; do
    order=$apps
    if [ $((round % 2)) -eq 0 ]; then
        order=$(echo "$apps" | tr ' ' '\n' | tail -r | tr '\n' ' ')
    fi
    for app in $order; do
        line=$(launch "$app" || true)
        if echo "$line" | grep -qE "^LAUNCH app=$app first_frame_ms=[0-9]+\.[0-9]+ "; then
            echo "round=$round $line" | tee -a "$raw"
        else
            echo "FAIL round=$round app=$app printed no launch time" >&2
            failures=$((failures + 1))
        fi
    done
    round=$((round + 1))
done

if [ "$failures" -ne 0 ]; then
    echo "$failures launches printed no time, so the results leave them out" >&2
    exit 1
fi

awk '
    {
        app = ""
        value = ""
        for (i = 1; i <= NF; i++) {
            split($i, pair, "=")
            if (pair[1] == "app") app = pair[2]
            if (pair[1] == "first_frame_ms") value = pair[2]
        }
        if (app != "" && value != "") samples[app] = samples[app] " " value
    }
    END {
        for (app in samples) {
            n = split(substr(samples[app], 2), values, " ")
            for (i = 1; i <= n; i++) for (j = i + 1; j <= n; j++) if (values[j] + 0 < values[i] + 0) {
                swap = values[i]; values[i] = values[j]; values[j] = swap
            }
            p50 = n % 2 ? values[(n + 1) / 2] : (values[n / 2] + values[n / 2 + 1]) / 2
            rank = int(0.99 * n)
            if (rank < 0.99 * n) rank++
            p99 = values[rank]
            printf "| %s | %d | %.1f | %.1f | %.1f | %.1f |\n", app, n, p50, p99, values[1], values[n]
        }
    }
' "$raw" | sort >"$raw.rows"
{
    echo "| App | Launches | p50 ms | p99 ms | Min ms | Max ms |"
    echo "|---|---:|---:|---:|---:|---:|"
    cat "$raw.rows"
} | tee "$results/launch-$kind.md"
rm -f "$raw.rows"
