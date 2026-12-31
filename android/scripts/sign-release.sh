#!/bin/sh
set -eu

archive=$1
folder=$(CDPATH='' cd -- "$(dirname "$2")" && pwd)
output=$folder/$(basename "$2")
if [ -z "${SIGNING_KEY-}" ] || [ -z "${SIGNING_PASSPHRASE-}" ]; then
    echo "SIGNING_KEY has to hold a private PGP key as text, and SIGNING_PASSPHRASE its passphrase." >&2
    exit 1
fi
work=$(mktemp -d)
GNUPGHOME=$work/keys
export GNUPGHOME
clean_up() {
    status=$?
    gpgconf --kill all || true
    rm -rf "$work"
    exit "$status"
}
trap clean_up EXIT
trap 'exit 1' INT TERM
mkdir -m 700 "$GNUPGHOME"
unzip -q "$archive" -d "$work/repository"

printf '%s\n' "$SIGNING_KEY" | gpg --batch --quiet --status-fd 3 --import 3> "$work/status"
key=$(awk '$2 == "IMPORT_OK" { print $4 }' "$work/status" | sort -u)
if [ "$(echo "$key" | wc -l)" -ne 1 ]; then
    echo "SIGNING_KEY has to hold one key and not several." >&2
    exit 1
fi

find "$work/repository" -type f ! -name '*.md5' ! -name '*.sha1' ! -name '*.sha256' ! -name '*.sha512' > "$work/files"
while IFS= read -r file; do
    printf '%s' "$SIGNING_PASSPHRASE" |
        gpg --batch --quiet --pinentry-mode loopback --passphrase-fd 0 --local-user "$key!" --armor --detach-sign "$file"
done < "$work/files"

rm -f "$output"
(cd "$work/repository" && zip -q -r -X "$output" .)
echo "Signed $(wc -l < "$work/files" | tr -d ' ') files with the key $key."
