#!/bin/sh
set -eu

if [ "$#" -ne 1 ]; then
    echo "usage: check-test-count.sh <folder with the results of all jobs>" >&2
    exit 2
fi
results=$1
root=$(CDPATH= cd -- "$(dirname "$0")/.." && pwd)
is_complete=true

check() {
    module=$1
    level=$2
    written=$(grep -rhE --include='*.kt' '^ *@Test$' "$root/$module/src/androidTest" | wc -l)
    finished=$(
        find "$results" -path "*/$module/build/*" -name "TEST-api$level.xml" -exec cat {} + |
            grep -o '<testcase name="[^"]*" classname="[^"]*"' | sort -u | wc -l
    )
    echo "API level $level: $((finished)) of $((written)) tests of $module ran."
    if [ "$finished" -ne "$written" ]; then
        is_complete=false
    fi
}

for level in 29 34 36; do
    check rork-markdown "$level"
done
check rork-markdown-compose 36

if [ "$is_complete" = false ]; then
    echo "Every test has to run in one job of each version. The parts in .github/workflows/ci.yml have to cover all shards." >&2
    exit 1
fi
