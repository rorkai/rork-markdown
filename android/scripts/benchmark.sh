#!/bin/sh
set -eu

root=$(CDPATH= cd -- "$(dirname "$0")/.." && pwd)
cd "$root"
package=com.example.markdown.benchmark
apk=benchmark/build/outputs/apk/release/benchmark-release.apk
sdk=$(sed -n 's/^sdk\.dir=//p' local.properties 2> /dev/null || true)
adb=${sdk:-${ANDROID_HOME-}}/platform-tools/adb
if [ ! -x "$adb" ]; then
    echo "Name the folder of the Android SDK as sdk.dir in android/local.properties, or in ANDROID_HOME." >&2
    exit 1
fi

ANDROID_SERIAL=$("$adb" get-serialno)
export ANDROID_SERIAL
present=$("$adb" shell pm list packages -u "$package")
if [ -n "$present" ]; then
    echo "The device already has the benchmark app. Remove it with \"adb uninstall $package\" and run this again." >&2
    exit 1
fi

folder=$(mktemp -d)
log=
is_installed=
result=0
clean_up() {
    status=$?
    if [ -n "$log" ]; then
        kill "$log" 2> /dev/null || true
    fi
    rm -r "$folder"
    if [ -n "$is_installed" ]; then
        if ! "$adb" uninstall "$package" > /dev/null; then
            echo "The device did not remove the benchmark app. Check that it is gone." >&2
            status=1
        fi
    fi
    echo "The benchmark took $(($(date +%s) - started)) s from the installation to the removal." >&2
    exit "$status"
}

started=$(date +%s)
trap clean_up EXIT
trap 'exit 1' INT TERM
is_installed=1
"$adb" install "$apk" >&2
mkfifo "$folder/log"
"$adb" shell am start -n "$package/.BenchmarkActivity" "$@" >&2
"$adb" shell "
    tries=0
    until process=\$(pidof $package); do
        if [ \$((tries += 1)) -gt 20 ]; then
            echo 'FAILED The app does not start.'
            exit
        fi
        sleep 1
    done
    logcat -v raw --pid=\$process -s Benchmark:I AndroidRuntime:E &
    reader=\$!
    trap 'kill \$reader; exit' HUP
    while [ -d /proc/\$process ] && [ -d /proc/\$reader ]; do sleep 2; done
    kill \$reader
    echo 'FAILED The app or its log ended.'
" < /dev/null > "$folder/log" &
log=$!

while IFS= read -r line; do
    case $line in
    "BENCHMARK "*)
        echo "$line"
        ;;
    "MEMORY "*)
        if ! "$adb" shell dumpsys meminfo "$package" < /dev/null | awk -v state="${line#MEMORY }" '
            /Java Heap:/ { java = $3 }
            /Native Heap:/ { native = $3 }
            /Graphics:/ { graphics = $2 }
            /TOTAL PSS:/ { total = $3 }
            END {
                number = "^[0-9]+$"
                if (java !~ number || native !~ number || graphics !~ number || total !~ number) exit 1
                printf "BENCHMARK {\"group\":\"memory\",\"state\":\"%s\",\"javaKilobytes\":%d,", state, java
                printf "\"nativeKilobytes\":%d,\"graphicsKilobytes\":%d,\"totalKilobytes\":%d}\n", native, graphics, total
            }'; then
            echo "The device did not tell the memory of the app in numbers that the script reads." >&2
            result=1
        fi
        "$adb" shell am broadcast -n "$package/.MemoryReceiver" < /dev/null > /dev/null
        ;;
    FINISHED)
        exit "$result"
        ;;
    "FAILED "* | "Process: $package,"*)
        echo "The benchmark stopped. $line" >&2
        exit 1
        ;;
    esac
done < "$folder/log"
echo "The connection to the device ended." >&2
exit 1
