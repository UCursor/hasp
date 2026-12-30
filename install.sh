#!/usr/bin/env sh
# hasp installer for Linux and macOS (POSIX sh)
# Usage: curl -fsSL https://raw.githubusercontent.com/UCursor/hasp/hasp-gemini/install.sh | sh
set -eu

REPO="UCursor/hasp"
INSTALL_DIR="${HASP_INSTALL_DIR:-$HOME/.local/bin}"
VERSION="${HASP_VERSION:-latest}"
SKIP_VERIFY="${HASP_SKIP_VERIFY:-0}"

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
curl -fsSL --proto '=https' --tlsv1.2 "${BASE_URL}/${ASSET}" -o "${TMP_DIR}/${ASSET}"

if [ "$SKIP_VERIFY" != "1" ]; then
  if ! curl -fsSL --proto '=https' --tlsv1.2 "${BASE_URL}/SHA256SUMS.txt" -o "${TMP_DIR}/SHA256SUMS.txt"; then
    echo "hasp install error: failed to download SHA256SUMS.txt (set HASP_SKIP_VERIFY=1 to bypass)" >&2
    exit 1
  fi
  EXPECTED="$(awk -v f="$ASSET" '($2 == f || $2 == "*"f) && $1 ~ /^[0-9a-fA-F]{64}$/ { print tolower($1); exit }' "${TMP_DIR}/SHA256SUMS.txt")"
  if [ -z "$EXPECTED" ]; then
    echo "hasp install error: SHA256SUMS.txt does not contain an entry for ${ASSET}" >&2
    exit 1
  fi
  if command -v sha256sum >/dev/null 2>&1; then
    ACTUAL="$(sha256sum "${TMP_DIR}/${ASSET}" | awk '{ print tolower($1) }')"
  elif command -v shasum >/dev/null 2>&1; then
    ACTUAL="$(shasum -a 256 "${TMP_DIR}/${ASSET}" | awk '{ print tolower($1) }')"
  else
    echo "hasp install error: neither sha256sum nor shasum is installed (set HASP_SKIP_VERIFY=1 to bypass)" >&2
    exit 1
  fi
  if [ "$ACTUAL" != "$EXPECTED" ]; then
    echo "hasp install error: SHA-256 mismatch for ${ASSET}" >&2
    echo "  expected: $EXPECTED" >&2
    echo "  actual:   $ACTUAL" >&2
    exit 1
  fi
  echo "SHA-256 verified."
fi

# Validate archive entries against path traversal (zip-slip) before extracting
tar -tzf "${TMP_DIR}/${ASSET}" | while IFS= read -r entry; do
  case "$entry" in
    /*|*../*|..|*/..)
      echo "hasp install error: unsafe archive entry '${entry}'" >&2
      exit 1
      ;;
  esac
done

EXTRACT_DIR="${TMP_DIR}/extract"
mkdir -p "$EXTRACT_DIR" "$INSTALL_DIR"
tar -xzf "${TMP_DIR}/${ASSET}" -C "$EXTRACT_DIR"

BIN_PATH="${EXTRACT_DIR}/hasp"
if [ -L "$BIN_PATH" ] || [ ! -f "$BIN_PATH" ]; then
  echo "hasp install error: archive did not contain a regular 'hasp' binary" >&2
  exit 1
fi

install -m 0755 "$BIN_PATH" "${INSTALL_DIR}/hasp"
echo "Installed hasp to ${INSTALL_DIR}/hasp"

case ":${PATH}:" in
  *":${INSTALL_DIR}:"*) ;;
  *) echo "Add to PATH: export PATH=\"${INSTALL_DIR}:\$PATH\"" ;;
esac
