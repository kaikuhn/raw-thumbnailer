#!/bin/sh
# Installs raw-thumbnailer from a release archive.
#
#   sudo ./install.sh                 install to /usr/local
#   sudo PREFIX=/usr ./install.sh     install to /usr
#   sudo ./install.sh --uninstall     remove again
set -eu

PREFIX="${PREFIX:-/usr/local}"
BINDIR="$PREFIX/bin"
THUMBDIR="$PREFIX/share/thumbnailers"
HERE=$(cd "$(dirname "$0")" && pwd)

if [ "${1:-}" = "--uninstall" ]; then
    rm -f "$BINDIR/raw-thumbnailer" "$THUMBDIR/raw-thumbnailer.thumbnailer"
    echo "raw-thumbnailer removed from $PREFIX."
    exit 0
fi

if [ ! -w "$PREFIX" ] && [ "$(id -u)" -ne 0 ]; then
    echo "No write access to $PREFIX – run with sudo." >&2
    exit 1
fi

install -Dm755 "$HERE/raw-thumbnailer" "$BINDIR/raw-thumbnailer"
mkdir -p "$THUMBDIR"
sed "s|@BINDIR@|$BINDIR|g" "$HERE/raw-thumbnailer.thumbnailer.in" > "$THUMBDIR/raw-thumbnailer.thumbnailer"
chmod 644 "$THUMBDIR/raw-thumbnailer.thumbnailer"
echo "raw-thumbnailer installed to $BINDIR."

# Warn about other thumbnailers that handle the same MIME types.
mimes=$(sed -n 's/^MimeType=//p' "$THUMBDIR/raw-thumbnailer.thumbnailer" | tr ';' ' ')
for dir in /usr/share/thumbnailers /usr/local/share/thumbnailers; do
    for f in "$dir"/*.thumbnailer; do
        [ -e "$f" ] || continue
        [ "$f" = "$THUMBDIR/raw-thumbnailer.thumbnailer" ] && continue
        for m in $mimes; do
            if grep -q "^MimeType=.*$m" "$f"; then
                echo "Warning: $f also handles $m – remove it to make sure raw-thumbnailer is used." >&2
                break
            fi
        done
    done
done

echo "To regenerate existing thumbnails, run as your normal user:"
echo "  rm -rf ~/.cache/thumbnails/* && nautilus -q"
