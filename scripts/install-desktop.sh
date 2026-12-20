#!/usr/bin/env bash
# Install BM::GitClient binary, SVG icon, and Linux .desktop launcher into ~/.local
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TARGET_DIR="${CARGO_TARGET_DIR:-/tmp/bm-git-check}"
BIN_PATH="${1:-${TARGET_DIR}/release/bm-git-client}"

if [[ ! -x "${BIN_PATH}" ]]; then
    echo "Release binary not found at ${BIN_PATH}; trying debug binary..."
    BIN_PATH="${TARGET_DIR}/debug/bm-git-client"
fi

if [[ ! -x "${BIN_PATH}" ]]; then
    echo "No built binary found. Run:" >&2
    echo "  cargo build --offline --release --target-dir ${TARGET_DIR}" >&2
    exit 1
fi

BIN_DEST="${HOME}/.local/bin/bm-git-client"
ICON_DEST="${HOME}/.local/share/icons/hicolor/scalable/apps/bm-git-client.svg"
DESKTOP_DEST="${HOME}/.local/share/applications/bm-git-client.desktop"

mkdir -p "$(dirname "${BIN_DEST}")" "$(dirname "${ICON_DEST}")" "$(dirname "${DESKTOP_DEST}")"
install -m 755 "${BIN_PATH}" "${BIN_DEST}"
install -m 644 "${ROOT_DIR}/assets/bm-git-client.svg" "${ICON_DEST}"
sed "s|^Exec=bm-git-client|Exec=${BIN_DEST}|" "${ROOT_DIR}/assets/bm-git-client.desktop" > "${DESKTOP_DEST}"
chmod 644 "${DESKTOP_DEST}"

if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$(dirname "${DESKTOP_DEST}")" || true
fi

echo "Installed:"
echo "  Binary:  ${BIN_DEST}"
echo "  Icon:    ${ICON_DEST}"
echo "  Desktop: ${DESKTOP_DEST}"
