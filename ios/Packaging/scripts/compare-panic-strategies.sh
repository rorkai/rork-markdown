#!/bin/sh
set -eu

here=$(cd "$(dirname "$0")/.." && pwd)
build=$(cd "$here/../.." && pwd)/.build/packaging
if [ $# -lt 2 ]; then
    echo "usage: compare-panic-strategies.sh <simulator|device> <udid or device id> [runs]" >&2
    exit 2
fi
kind=$1
target=$2
runs=${3:-5}
out="$build/results/panic-strategies-$kind.txt"
mkdir -p "$(dirname "$out")"
: >"$out"

run=1
while [ "$run" -le "$runs" ]; do
    for variant in plain abort; do
        if ! APPS=${APPS:-PrelinkedCore PrelinkedBoth Dynamic} \
            sh "$here/scripts/run-gates.sh" "$variant" "$kind" "$target" bench >"$out.run"; then
            cat "$out.run"
            exit 1
        fi
        sed "s/^run=1 /run=$run variant=$variant /" "$out.run" | tee -a "$out"
    done
    run=$((run + 1))
done

awk '
    {
        for (i = 1; i <= NF; i++) {
            split($i, pair, "=")
            value[pair[1]] = pair[2]
        }
        key = value["app"] " " value["variant"]
        crossing[key] = crossing[key] " " value["crossing_ns_p50"]
        append_[key] = append_[key] " " value["empty_append_ns_p50"]
        keys[key] = 1
    }
    function median(list,    n, values, i, j, swap) {
        n = split(substr(list, 2), values, " ")
        for (i = 1; i <= n; i++) for (j = i + 1; j <= n; j++) if (values[j] + 0 < values[i] + 0) {
            swap = values[i]; values[i] = values[j]; values[j] = swap
        }
        return n % 2 ? values[(n + 1) / 2] : (values[n / 2] + values[n / 2 + 1]) / 2
    }
    END {
        for (key in keys) {
            split(key, parts, " ")
            strategy = parts[2]
            if (strategy == "plain") strategy = "unwind"
            runs = split(substr(crossing[key], 2), unused, " ")
            printf "| %s | %s | %d | %.2f | %.2f |\n", parts[1], strategy, runs, median(crossing[key]), median(append_[key])
        }
    }
' "$out" >"$out.rows"
sort -o "$out.rows" "$out.rows"
{
    echo "| App | Panic strategy | Runs | Bare crossing p50 ns, median of runs | Empty append p50 ns, median of runs |"
    echo "|---|---|---:|---:|---:|"
    cat "$out.rows"
} | tee "${out%.txt}.md"
rm -f "$out.rows" "$out.run"
