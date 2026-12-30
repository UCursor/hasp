#!/usr/bin/env sh
# hasp installer for Linux and macOS (POSIX sh)
# Usage: curl -fsSL https://raw.githubusercontent.com/UCursor/hasp/hasp-gemini/install.sh | sh
set -eu

REPO="UCursor/hasp"
INSTALL_DIR="${HASP_INSTALL_DIR:-$HOME/.local/bin}"
VERSION="${HASP_VERSION:-latest}"

need() {
  if ! command -v "$1" >/dev/null 2>&1; then
    echo "hasp install error: missing required command '$1'" >&2
    exit 1
  fi
}

need curl
need tar

OS="$(uname -s)"
ARCH="$(uname -m)"

case "$OS" in
  Linux)  OS_TAG="linux" ;;
  Darwin) OS_TAG="macos" ;;
  *)
    echo "hasp install error: unsupported OS '$OS'" >&2
    exit 1
    ;;
esac

case "$ARCH" in
  x86_64|amd64) ARCH_TAG="x86_64" ;;
  arm64|aarch64) ARCH_TAG="arm64" ;;
  *)
    echo "hasp install error: unsupported architecture '$ARCH'" >&2
    exit 1
    ;;
esac

ASSET="hasp-${OS_TAG}-${ARCH_TAG}.tar.gz"
if [ "$VERSION" = "latest" ]; then
  BASE_URL="https://github.com/${REPO}/releases/latest/download"
else
  BASE_URL="https://github.com/${REPO}/releases/download/${VERSION}"
fi

TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT INT TERM

echo "Downloading ${ASSET}..."
curl -fsSL "${BASE_URL}/${ASSET}" -o "${TMP_DIR}/${ASSET}"

# Verify SHA-256 if SHA256SUMS.txt is published for this release
if curl -fsSL "${BASE_URL}/SHA256SUMS.txt" -o "${TMP_DIR}/SHA256SUMS.txt" 2>/dev/null; then
  EXPECTED="$(awk -v f="$ASSET" '$2 == f || $2 == "*"f { print $1 }' "${TMP_DIR}/SHA256SUMS.txt")"
  if [ -n "$EXPECTED" ]; then
    if command -v sha256sum >/dev/null 2>&1; then
      ACTUAL="$(sha256sum "${TMP_DIR}/${ASSET}" | awk '{ print $1 }')"
    elif command -v shasum >/dev/null 2>&1; then
      ACTUAL="$(shasum -a 256 "${TMP_DIR}/${ASSET}" | awk '{ print $1 }')"
    else
      ACTUAL=""
    fi
    if [ -n "$ACTUAL" ] && [ "$ACTUAL" != "$EXPECTED" ]; then
      echo "hasp install error: SHA-256 mismatch for ${ASSET}" >&2
      echo "  expected: $EXPECTED" >&2
      echo "  actual:   $ACTUAL" >&2
      exit 1
    fi
    echo "SHA-256 verified."
  fi
fi

mkdir -p "$INSTALL_DIR"
tar -xzf "${TMP_DIR}/${ASSET}" -C "$TMP_DIR"

if [ ! -f "${TMP_DIR}/hasp" ]; then
  echo "hasp install error: archive did not contain 'hasp' binary" >&2
  exit 1
fi

install -m 0755 "${TMP_DIR}/hasp" "${INSTALL_DIR}/hasp"
echo "Installed hasp to ${INSTALL_DIR}/hasp"

case ":${PATH}:" in
  *":${INSTALL_DIR}:"*) ;;
  *) echo "Add to PATH: export PATH=\"${INSTALL_DIR}:\$PATH\"" ;;
esac
