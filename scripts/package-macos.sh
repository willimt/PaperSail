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

python3 "${ROOT_DIR}/scripts/check-macos-version.py" "$ARCH_LABEL" "$APP_DIR"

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

ICON_PNG="${ROOT_DIR}/assets/icons/PaperSail.png"
if [[ -f "$ICON_PNG" ]] && command -v sips >/dev/null 2>&1 && command -v iconutil >/dev/null 2>&1; then
  ICONSET_DIR="${STAGE_DIR}/PaperSail.iconset"
  rm -rf "$ICONSET_DIR"
  mkdir -p "$ICONSET_DIR"
  for spec in \
    "16 icon_16x16.png" \
    "32 icon_16x16@2x.png" \
    "32 icon_32x32.png" \
    "64 icon_32x32@2x.png" \
    "128 icon_128x128.png" \
    "256 icon_128x128@2x.png" \
    "256 icon_256x256.png" \
    "512 icon_256x256@2x.png" \
    "512 icon_512x512.png" \
    "1024 icon_512x512@2x.png"; do
    px="${spec%% *}"
    name="${spec#* }"
    sips -z "$px" "$px" "$ICON_PNG" --out "${ICONSET_DIR}/${name}" >/dev/null
  done
  iconutil -c icns "$ICONSET_DIR" -o "${APP_DIR}/Contents/Resources/PaperSail.icns"
  rm -rf "$ICONSET_DIR"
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
