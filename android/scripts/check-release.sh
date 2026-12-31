#!/bin/sh
set -eu

version=$1
archive=$2
root=$(CDPATH='' cd -- "$(dirname "$0")/../.." && pwd)
work=$(mktemp -d)
app=
clean_up() {
    status=$?
    if [ -n "$app" ]; then
        "$adb" uninstall "$app" > /dev/null || true
    fi
    rm -r "$work"
    exit "$status"
}
trap clean_up EXIT
trap 'exit 1' INT TERM
unzip -q "$archive" -d "$work/repository"

cd "$root"
sdk=$(sed -n 's/^sdk\.dir=//p' android/local.properties 2> /dev/null || true)
ANDROID_HOME=${sdk:-${ANDROID_HOME-}}
export ANDROID_HOME
adb=$ANDROID_HOME/platform-tools/adb
if [ ! -x "$adb" ]; then
    echo "Name the folder of the Android SDK as sdk.dir in android/local.properties, or in ANDROID_HOME." >&2
    exit 1
fi
ANDROID_SERIAL=$("$adb" get-serialno)
export ANDROID_SERIAL
package=com.example.markdown.check
"$adb" shell pm list packages -u "$package" > "$work/packages"
for module in views compose; do
    if tr -d '\r' < "$work/packages" | grep -qx "package:$package.$module"; then
        echo "The device already has the app with $module. Remove it with \"adb uninstall $package.$module\" and run this again." >&2
        exit 1
    fi
done

android/gradlew --project-dir android/checks assembleRelease \
    "-PlibraryRepository=$work/repository" "-PlibraryVersion=$version"

shows_text() {
    "$adb" exec-out uiautomator dump /dev/tty > "$work/screen.xml"
    grep -q 'text="t equals p dot n"' "$work/screen.xml" && grep -q 'text="Add the parts"' "$work/screen.xml"
}

for module in views compose; do
    apk=android/checks/$module/build/outputs/apk/release/$module-release.apk
    for file in LICENSE NOTICE; do
        unzip -p "$apk" "assets/com.rork.markdown/$file" > "$work/$file"
        cmp "$file" "$work/$file"
    done
    "$adb" install "$apk"
    app=$package.$module
    started=$("$adb" shell date "+%s.000")
    "$adb" shell am start -n "$app/$package.CheckActivity"
    deadline=$(($(date +%s) + 60))
    until shows_text; do
        if [ "$(date +%s)" -ge "$deadline" ]; then
            echo "The app with $module did not show the formula and the last line of its text. The window in front, any text of the app and its crashes follow." >&2
            "$adb" shell dumpsys window | grep mCurrentFocus >&2 || true
            grep '^ERROR' "$work/screen.xml" >&2 || true
            tr '>' '\n' < "$work/screen.xml" | grep -F "package=\"$app\"" | sed -n 's/.* text="\([^"][^"]*\)".*/\1/p' >&2
            "$adb" logcat -d -b crash -v threadtime -T "$started" |
                awk -v app="$app" '
                    { line[NR] = $0; process[NR] = $3 }
                    index($0, app) { shown[$3] = 1 }
                    END { for (i = 1; i <= NR; i++) if (process[i] in shown) print line[i] }
                ' >&2
            exit 1
        fi
        sleep 1
    done
    "$adb" uninstall "$app"
    app=
done
echo "Apps with views and with Jetpack Compose take $version from the archive, build with R8, show a text that grows, and get both license files."
