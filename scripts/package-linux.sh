#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
RUST_TARGET=""

while [[ $# -gt 0 ]]; do
  case "$1" in
    --target)
      RUST_TARGET="${2:-}"
      shift 2
      ;;
    *)
      echo "Unknown option: $1" >&2
      exit 1
      ;;
  esac
done

if [[ -z "$RUST_TARGET" ]]; then
  case "$(uname -m)" in
    x86_64) RUST_TARGET="x86_64-unknown-linux-gnu" ;;
    aarch64|arm64) RUST_TARGET="aarch64-unknown-linux-gnu" ;;
    *)
      echo "Unsupported Linux architecture: $(uname -m)" >&2
      exit 1
      ;;
  esac
fi

case "$RUST_TARGET" in
  x86_64-unknown-linux-gnu)
    PDFIUM_TARGET="linux-x64"
    ARCH_LABEL="x64"
    ;;
  aarch64-unknown-linux-gnu)
    PDFIUM_TARGET="linux-arm64"
    ARCH_LABEL="arm64"
    ;;
  *)
    echo "Unsupported Linux target: $RUST_TARGET" >&2
    exit 1
    ;;
esac

"${ROOT_DIR}/scripts/get-pdfium.sh" --target "$PDFIUM_TARGET"

cargo build --release --locked --manifest-path "${ROOT_DIR}/Cargo.toml" --target "$RUST_TARGET"

STAGE_DIR="${ROOT_DIR}/dist/linux-${ARCH_LABEL}"
APP_DIR="${STAGE_DIR}/PaperSail"
rm -rf "$STAGE_DIR"
mkdir -p \
  "${APP_DIR}/dictionaries" \
  "${APP_DIR}/tools" \
  "${APP_DIR}/licenses/pdfium"

cp -f "${ROOT_DIR}/target/${RUST_TARGET}/release/papersail" "${APP_DIR}/papersail"
chmod 0755 "${APP_DIR}/papersail"
: > "${APP_DIR}/PaperSail.portable"

cp -f "${ROOT_DIR}/vendor/pdfium/lib/libpdfium.so" "${APP_DIR}/libpdfium.so"
chmod 0755 "${APP_DIR}/libpdfium.so"

cp -f "${ROOT_DIR}/packaging/linux/papersail.desktop" "${APP_DIR}/papersail.desktop"
cp -f "${ROOT_DIR}/assets/icons/PaperSail.png" "${APP_DIR}/PaperSail.png"
cp -f "${ROOT_DIR}/assets/dictionary/sumatra-text-v1.pack.gz" "${APP_DIR}/dictionaries/sumatra-text-v1.pack.gz"
cp -f "${ROOT_DIR}/assets/mermaid/mermaid.min.js.gz" "${APP_DIR}/tools/mermaid.min.js.gz"
cp -f "${ROOT_DIR}/assets/dictionary/SumatraDict-NOTICE.txt" "${APP_DIR}/licenses/"
cp -f "${ROOT_DIR}/assets/mermaid/MERMAID-NOTICE.txt" "${APP_DIR}/licenses/"
if [[ -f "${ROOT_DIR}/vendor/pdfium/LICENSE" ]]; then
  cp -f "${ROOT_DIR}/vendor/pdfium/LICENSE" "${APP_DIR}/licenses/pdfium/"
fi
if [[ -d "${ROOT_DIR}/vendor/pdfium/licenses" ]]; then
  cp -Rf "${ROOT_DIR}/vendor/pdfium/licenses/"* "${APP_DIR}/licenses/pdfium/"
fi

TAR_PATH="${ROOT_DIR}/dist/PaperSail-linux-${ARCH_LABEL}.tar.gz"
rm -f "$TAR_PATH"
tar -C "$STAGE_DIR" -czf "$TAR_PATH" PaperSail

echo "Built Linux package: ${TAR_PATH}"
