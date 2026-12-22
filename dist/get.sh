#!/bin/sh
# One-line installer for raw-thumbnailer.
#
#   curl -fsSL https://raw.githubusercontent.com/kaikuhn/raw-thumbnailer/main/dist/get.sh | sh
#
# Downloads the latest release archive for this machine into a temporary
# directory, verifies its checksum and runs the bundled install.sh.
#
# Environment variables:
#   VERSION=v0.1.0   install a specific release instead of the latest
#   PREFIX=/usr      install location (default: /usr/local)
set -eu

REPO="kaikuhn/raw-thumbnailer"
REPO_URL="${REPO_URL:-https://github.com/$REPO}"

fail() {
    echo "raw-thumbnailer: $*" >&2
    exit 1
}

need() {
    command -v "$1" >/dev/null 2>&1 || fail "required tool not found: $1"
}

# Everything runs inside main, so a partially downloaded script does nothing.
main() {
    [ "$(uname -s)" = Linux ] || fail "only Linux is supported"
    case "$(uname -m)" in
        x86_64 | amd64) arch=x86_64 ;;
        aarch64 | arm64) arch=aarch64 ;;
        *) fail "unsupported architecture: $(uname -m)" ;;
    esac
    need curl
    need tar
    need sha256sum

    # The latest tag is taken from the redirect of /releases/latest
    # (no API rate limit, no JSON parsing needed).
    tag="${VERSION:-}"
    if [ -z "$tag" ]; then
        tag=$(curl -fsSLI -o /dev/null -w '%{url_effective}' "$REPO_URL/releases/latest")
        tag=${tag##*/}
    fi
    case "$tag" in
        v*) ;;
        *) fail "no release found" ;;
    esac

    name="raw-thumbnailer-$tag-$arch-linux"
    url="$REPO_URL/releases/download/$tag/$name.tar.gz"
    tmp=$(mktemp -d)
    trap 'rm -rf "$tmp"' EXIT

    echo "Downloading $name ..."
    curl -fsSL -o "$tmp/$name.tar.gz" "$url" || fail "download failed: $url"
    curl -fsSL -o "$tmp/$name.tar.gz.sha256" "$url.sha256" || fail "download failed: $url.sha256"
    (cd "$tmp" && sha256sum -c --quiet "$name.tar.gz.sha256") || fail "checksum mismatch"
    tar xzf "$tmp/$name.tar.gz" -C "$tmp"

    prefix="${PREFIX:-/usr/local}"
    if [ "$(id -u)" -eq 0 ] || [ -w "$prefix" ]; then
        PREFIX="$prefix" "$tmp/$name/install.sh"
    else
        echo "Root privileges are needed to install to $prefix."
        sudo env PREFIX="$prefix" "$tmp/$name/install.sh"
    fi
}

main "$@"
