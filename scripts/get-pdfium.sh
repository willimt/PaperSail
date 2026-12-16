#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VERSION="8179"
TARGET=""

while [[ $# -gt 0 ]]; do
  case "$1" in
    --target)
      TARGET="${2:-}"
      shift 2
      ;;
    *)
      echo "Unknown option: $1" >&2
      exit 1
      ;;
  esac
done

if [[ -z "$TARGET" ]]; then
  OS="$(uname -s)"
  ARCH="$(uname -m)"
  case "${OS}:${ARCH}" in
    Darwin:arm64) TARGET="mac-arm64" ;;
    Darwin:x86_64) TARGET="mac-x64" ;;
    Linux:x86_64) TARGET="linux-x64" ;;
    Linux:aarch64|Linux:arm64) TARGET="linux-arm64" ;;
    *)
      echo "Unsupported host platform for get-pdfium.sh: ${OS} ${ARCH}" >&2
      exit 1
      ;;
  esac
fi

case "$TARGET" in
  mac-arm64)
    HASH="44b7c6f55dd33454d0909728bd0adf6c86a8e141b36f07a6b6f50e228e1dfb46"
    LIB_NAME="libpdfium.dylib"
    ;;
  mac-x64)
    HASH="b29bbfe37efcad5b443fa3556c0485ec96fc1992d5b19d84df49d48fbed1d0d2"
    LIB_NAME="libpdfium.dylib"
    ;;
  linux-x64)
    HASH="b4766a6bf2856efbcc6c3cc7d6ae9022bdc6bb36ddc1acdd92d1f1873f773f4b"
    LIB_NAME="libpdfium.so"
    ;;
  linux-arm64)
    HASH="18bb6d568257b28d14f6c3b8bfb48caf73d4615b319ca4d43b424c2a03431d9f"
    LIB_NAME="libpdfium.so"
    ;;
  *)
    echo "Unsupported target: $TARGET" >&2
    exit 1
    ;;
esac

WORK_DIR="${ROOT_DIR}/.build/pdfium-${VERSION}-${TARGET}"
VENDOR_DIR="${ROOT_DIR}/vendor/pdfium"
ARCHIVE="${WORK_DIR}/pdfium-${TARGET}.tgz"
URL="https://github.com/bblanchon/pdfium-binaries/releases/download/chromium/${VERSION}/pdfium-${TARGET}.tgz"

sha256_file() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | awk '{print $1}'
  else
    shasum -a 256 "$1" | awk '{print $1}'
  fi
}

mkdir -p "$WORK_DIR" "$VENDOR_DIR/lib"

if [[ ! -f "$ARCHIVE" ]] || [[ "$(sha256_file "$ARCHIVE")" != "$HASH" ]]; then
  echo "Downloading PDFium (${TARGET}, chromium/${VERSION})..."
  DOWNLOADED=0
  TOKEN="${GH_TOKEN:-${GITHUB_TOKEN:-}}"
  if [[ -n "$TOKEN" ]] && command -v gh >/dev/null 2>&1; then
    if GH_TOKEN="$TOKEN" gh release download "chromium/${VERSION}" \
      -R bblanchon/pdfium-binaries \
      -p "pdfium-${TARGET}.tgz" \
      -D "$WORK_DIR" \
      --clobber; then
      DOWNLOADED=1
    fi
  fi
  if [[ "$DOWNLOADED" -ne 1 ]]; then
    curl -fL --retry 5 --retry-delay 3 --retry-all-errors \
      -A "PaperSail-Build" \
      "$URL" -o "$ARCHIVE"
  fi
fi

ACTUAL_HASH="$(sha256_file "$ARCHIVE")"
if [[ "$ACTUAL_HASH" != "$HASH" ]]; then
  echo "PDFium SHA-256 mismatch: expected ${HASH}, got ${ACTUAL_HASH}" >&2
  exit 1
fi

tar -xzf "$ARCHIVE" -C "$WORK_DIR"
cp -f "${WORK_DIR}/lib/${LIB_NAME}" "${VENDOR_DIR}/lib/${LIB_NAME}"
cp -f "${WORK_DIR}/lib/${LIB_NAME}" "${VENDOR_DIR}/${LIB_NAME}"
chmod 0755 "${VENDOR_DIR}/lib/${LIB_NAME}" "${VENDOR_DIR}/${LIB_NAME}"

for item in "${WORK_DIR}"/LICENSE* "${WORK_DIR}"/NOTICE* "${WORK_DIR}"/licenses; do
  if [[ -e "$item" ]]; then
    cp -Rf "$item" "${VENDOR_DIR}/"
  fi
done

echo "PDFium chromium/${VERSION} (${TARGET}) installed in ${VENDOR_DIR}"
