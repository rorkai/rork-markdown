normalized_path() {
    normalized=
    path_ifs=$IFS
    IFS=/
    set -f
    for part in $1; do
        case $part in
        '' | .) ;;
        ..) normalized=${normalized%/*} ;;
        *) normalized=$normalized/$part ;;
        esac
    done
    set +f
    IFS=$path_ifs
    printf '%s\n' "${normalized:-/}"
}

spellings() {
    for path in "$@"; do
        printf '%s\n' "$path"
        normalized_path "$path"
        (cd "$path" 2> /dev/null && pwd -P) || true
    done | sed 's#//*$##' | sed '/^$/d' | sort -u
}

physical_root=$(cd "$root" && pwd -P)
cargo_home=${CARGO_HOME:-$HOME/.cargo}
case $cargo_home in
/*) ;;
*) cargo_home=$physical_root/$cargo_home ;;
esac
root_paths=$(spellings "$root")
cargo_home_paths=$(spellings "$cargo_home")
home_paths=$(spellings "$HOME")
