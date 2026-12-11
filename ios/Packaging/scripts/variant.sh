case ${variant:?} in
plain | injection | abort) ;;
*)
    echo "The variant is $variant. Use plain, injection or abort." >&2
    exit 2
    ;;
esac
