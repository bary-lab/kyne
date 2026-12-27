#!/bin/sh
# Kyne one-command verified installer (macOS arm64 & Linux x86_64)
# Usage:
#   curl -fsSL https://raw.githubusercontent.com/bary-lab/kyne/main/install.sh | sh
#   curl -fsSL https://raw.githubusercontent.com/bary-lab/kyne/main/install.sh | sh -s -- --lite
#   KYNE_INSTALL_DIR=/usr/local/bin sh install.sh --version v4.4.0

set -eu

REPO="bary-lab/kyne"
VARIANT="kyne"
VERSION="${KYNE_VERSION:-}"
INSTALL_DIR="${KYNE_INSTALL_DIR:-$HOME/.local/bin}"

usage() {
    cat <<'EOF'
Kyne verified binary installer

Options:
  --lite              Install CPU-only kyne-lite (~1.2 MiB, zero GPU deps)
  --version <vX.Y.Z>  Install a specific release tag (default: latest)
  --dir <path>        Installation directory (default: $KYNE_INSTALL_DIR or ~/.local/bin)
  -h, --help          Show this help message
EOF
}

while [ "$#" -gt 0 ]; do
    case "$1" in
        --lite)
            VARIANT="kyne-lite"
            shift
            ;;
        --version)
            [ "$#" -ge 2 ] || { echo "error: --version requires a tag (e.g. v4.4.0)" >&2; exit 1; }
            VERSION="$2"
            shift 2
            ;;
        --dir)
            [ "$#" -ge 2 ] || { echo "error: --dir requires a path" >&2; exit 1; }
            INSTALL_DIR="$2"
            shift 2
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            echo "error: unknown option '$1' (run with --help)" >&2
            exit 1
            ;;
    esac
done

need_cmd() {
    command -v "$1" >/dev/null 2>&1 || {
        echo "error: required command '$1' not found" >&2
        exit 1
    }
}

need_cmd curl
need_cmd tar

OS="$(uname -s)"
ARCH="$(uname -m)"
case "$OS:$ARCH" in
    Darwin:arm64|Darwin:aarch64)
        TARGET="macos-arm64"
        ;;
    Linux:x86_64|Linux:amd64)
        TARGET="linux-x86_64"
        ;;
    *)
        echo "error: unsupported platform ${OS}/${ARCH} (prebuilt binaries: macos-arm64, linux-x86_64; build from source with 'cargo install')" >&2
        exit 1
        ;;
esac

if [ -z "$VERSION" ]; then
    EFFECTIVE_URL="$(curl -fsSLI --retry 3 --retry-delay 1 -o /dev/null -w '%{url_effective}' "https://github.com/${REPO}/releases/latest")"
    VERSION="${EFFECTIVE_URL##*/}"
    case "$VERSION" in
        v*) ;;
        *)
            echo "error: failed to resolve latest release tag from ${EFFECTIVE_URL}" >&2
            exit 1
            ;;
    esac
fi

ARCHIVE="${VARIANT}-${VERSION}-${TARGET}.tar.gz"
BASE_URL="https://github.com/${REPO}/releases/download/${VERSION}"
TMP_DIR="$(mktemp -d 2>/dev/null || mktemp -d -t kyne-install)"
trap 'rm -rf "$TMP_DIR"' EXIT INT TERM

echo "Installing ${VARIANT} ${VERSION} (${TARGET})..."
curl -fsSL --retry 3 --retry-delay 1 "${BASE_URL}/${ARCHIVE}" -o "${TMP_DIR}/${ARCHIVE}"
curl -fsSL --retry 3 --retry-delay 1 "${BASE_URL}/SHA256SUMS.txt" -o "${TMP_DIR}/SHA256SUMS.txt"

EXPECTED="$(awk -v f="$ARCHIVE" '$2 == f || $2 == "*" f { print $1; exit }' "${TMP_DIR}/SHA256SUMS.txt")"
if [ -z "$EXPECTED" ]; then
    echo "error: checksum entry for ${ARCHIVE} not found in SHA256SUMS.txt" >&2
    exit 1
fi

if command -v sha256sum >/dev/null 2>&1; then
    ACTUAL="$(sha256sum "${TMP_DIR}/${ARCHIVE}" | awk '{ print $1 }')"
elif command -v shasum >/dev/null 2>&1; then
    ACTUAL="$(shasum -a 256 "${TMP_DIR}/${ARCHIVE}" | awk '{ print $1 }')"
else
    echo "error: neither sha256sum nor shasum found for SHA-256 verification" >&2
    exit 1
fi

if [ "$ACTUAL" != "$EXPECTED" ]; then
    echo "error: SHA-256 mismatch for ${ARCHIVE}" >&2
    echo "  expected: ${EXPECTED}" >&2
    echo "  actual:   ${ACTUAL}" >&2
    exit 1
fi
echo "SHA-256 verified: ${ACTUAL}"

tar -xzf "${TMP_DIR}/${ARCHIVE}" -C "${TMP_DIR}"
BIN_SRC="${TMP_DIR}/${VARIANT}-${VERSION}-${TARGET}/${VARIANT}"
if [ ! -f "$BIN_SRC" ]; then
    echo "error: extracted binary not found at ${BIN_SRC}" >&2
    exit 1
fi

mkdir -p "$INSTALL_DIR"
cp "$BIN_SRC" "${INSTALL_DIR}/${VARIANT}"
chmod +x "${INSTALL_DIR}/${VARIANT}"

echo "Installed to ${INSTALL_DIR}/${VARIANT}"
"${INSTALL_DIR}/${VARIANT}" --version

case ":${PATH}:" in
    *":${INSTALL_DIR}:"*) ;;
    *)
        echo ""
        echo "Note: add ${INSTALL_DIR} to your PATH:"
        echo "  export PATH=\"${INSTALL_DIR}:\$PATH\""
        ;;
esac
