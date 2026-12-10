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
    arm64) RUST_TARGET="aarch64-apple-darwin" ;;
    x86_64) RUST_TARGET="x86_64-apple-darwin" ;;
    *)
      echo "Unsupported macOS architecture: $(uname -m)" >&2
      exit 1
      ;;
  esac
fi

case "$RUST_TARGET" in
  aarch64-apple-darwin)
    PDFIUM_TARGET="mac-arm64"
    ARCH_LABEL="arm64"
    ;;
  x86_64-apple-darwin)
    PDFIUM_TARGET="mac-x64"
    ARCH_LABEL="x64"
    ;;
  *)
    echo "Unsupported macOS target: $RUST_TARGET" >&2
    exit 1
    ;;
esac

VERSION="$(sed -n 's/^version = "\([^"]*\)"/\1/p' "${ROOT_DIR}/Cargo.toml" | head -n 1)"
if [[ -z "$VERSION" ]]; then
  echo "Failed to read version from Cargo.toml" >&2
  exit 1
fi

"${ROOT_DIR}/scripts/get-pdfium.sh" --target "$PDFIUM_TARGET"

cargo build --release --locked --manifest-path "${ROOT_DIR}/Cargo.toml" --target "$RUST_TARGET"

STAGE_DIR="${ROOT_DIR}/dist/macos-${ARCH_LABEL}"
APP_DIR="${STAGE_DIR}/PaperSail.app"
rm -rf "$STAGE_DIR"
mkdir -p \
  "${APP_DIR}/Contents/MacOS" \
  "${APP_DIR}/Contents/Frameworks" \
  "${APP_DIR}/Contents/Resources/dictionaries" \
  "${APP_DIR}/Contents/Resources/tools" \
  "${APP_DIR}/Contents/Resources/licenses/pdfium"

sed "s/__VERSION__/${VERSION}/g" "${ROOT_DIR}/packaging/macos/Info.plist" > "${APP_DIR}/Contents/Info.plist"
cp -f "${ROOT_DIR}/target/${RUST_TARGET}/release/papersail" "${APP_DIR}/Contents/MacOS/papersail"
chmod 0755 "${APP_DIR}/Contents/MacOS/papersail"

cp -f "${ROOT_DIR}/vendor/pdfium/lib/libpdfium.dylib" "${APP_DIR}/Contents/Frameworks/libpdfium.dylib"
chmod 0755 "${APP_DIR}/Contents/Frameworks/libpdfium.dylib"

cp -f "${ROOT_DIR}/assets/dictionary/sumatra-text-v1.pack.gz" "${APP_DIR}/Contents/Resources/dictionaries/sumatra-text-v1.pack.gz"
cp -f "${ROOT_DIR}/assets/mermaid/mermaid.min.js.gz" "${APP_DIR}/Contents/Resources/tools/mermaid.min.js.gz"
cp -f "${ROOT_DIR}/assets/dictionary/SumatraDict-NOTICE.txt" "${APP_DIR}/Contents/Resources/licenses/"
cp -f "${ROOT_DIR}/assets/mermaid/MERMAID-NOTICE.txt" "${APP_DIR}/Contents/Resources/licenses/"
if [[ -f "${ROOT_DIR}/vendor/pdfium/LICENSE" ]]; then
  cp -f "${ROOT_DIR}/vendor/pdfium/LICENSE" "${APP_DIR}/Contents/Resources/licenses/pdfium/"
fi
if [[ -d "${ROOT_DIR}/vendor/pdfium/licenses" ]]; then
  cp -Rf "${ROOT_DIR}/vendor/pdfium/licenses/"* "${APP_DIR}/Contents/Resources/licenses/pdfium/"
fi

codesign --force --deep --sign - "$APP_DIR"

TAR_PATH="${ROOT_DIR}/dist/PaperSail-macos-${ARCH_LABEL}.tar.gz"
DMG_PATH="${ROOT_DIR}/dist/PaperSail-macos-${ARCH_LABEL}.dmg"
rm -f "$TAR_PATH" "$DMG_PATH"

tar -C "$STAGE_DIR" -czf "$TAR_PATH" PaperSail.app
ln -sfn /Applications "${STAGE_DIR}/Applications"
for attempt in 1 2 3; do
  if hdiutil create -volname "PaperSail" -srcfolder "$STAGE_DIR" -ov -format UDZO "$DMG_PATH"; then
    break
  fi
  if [[ "$attempt" -eq 3 ]]; then
    echo "hdiutil create failed after 3 attempts" >&2
    exit 1
  fi
  sleep 2
done

echo "Built macOS packages:"
echo "  ${TAR_PATH}"
echo "  ${DMG_PATH}"
