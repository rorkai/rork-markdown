#!/bin/sh
set -eu

archive=$1
scripts=$(CDPATH='' cd -- "$(dirname "$0")" && pwd)
work=$(mktemp -d)
clean_up() {
    status=$?
    for home in maker reader; do
        GNUPGHOME=$work/$home gpgconf --kill all || true
    done
    rm -rf "$work"
    exit "$status"
}
trap clean_up EXIT
trap 'exit 1' INT TERM
mkdir -m 700 "$work/maker" "$work/reader"

SIGNING_PASSPHRASE=$(openssl rand -hex 16)
printf '%s' "$SIGNING_PASSPHRASE" |
    GNUPGHOME=$work/maker gpg --batch --quiet --pinentry-mode loopback --passphrase-fd 0 \
        --quick-generate-key "Signing check <release@example.com>" default default 1d
SIGNING_KEY=$(printf '%s' "$SIGNING_PASSPHRASE" |
    GNUPGHOME=$work/maker gpg --batch --quiet --pinentry-mode loopback --passphrase-fd 0 --armor --export-secret-keys)
export SIGNING_KEY SIGNING_PASSPHRASE
"$scripts/sign-release.sh" "$archive" "$work/signed.zip"

GNUPGHOME=$work/maker gpg --batch --armor --export > "$work/public.asc"
export GNUPGHOME="$work/reader"
gpg --batch --quiet --status-fd 3 --import "$work/public.asc" 3> "$work/status"
key=$(awk '$2 == "IMPORT_OK" { print $4 }' "$work/status")
unzip -q "$archive" -d "$work/built"
unzip -q "$work/signed.zip" -d "$work/signed"
find "$work/built" -type f ! -name '*.md5' ! -name '*.sha1' ! -name '*.sha256' ! -name '*.sha512' > "$work/files"
[ -s "$work/files" ]
while IFS= read -r built; do
    name=${built#"$work/built/"}
    signed=$work/signed/$name
    cmp "$built" "$signed"
    gpg --batch --status-fd 1 --verify "$signed.asc" "$signed" 2> /dev/null | grep -q "^\[GNUPG:\] VALIDSIG $key " || {
        echo "The primary key did not sign $name." >&2
        exit 1
    }
    for hash in md5 sha1; do
        if [ "$(openssl dgst "-$hash" -r "$signed" | cut -d ' ' -f 1)" != "$(cat "$signed.$hash")" ]; then
            echo "$name.$hash does not hold the checksum of its file." >&2
            exit 1
        fi
    done
done < "$work/files"
echo "Each of the $(wc -l < "$work/files" | tr -d ' ') files has a signature of the primary key and its two checksums."
