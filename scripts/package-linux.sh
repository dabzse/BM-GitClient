#!/usr/bin/env bash

# Package BM::GitClient release artifacts on Linux:
# 1. Fedora (.rpm)
# 2. Debian / Linux Mint / Ubuntu (.deb)
# 3. Standard .tar.xz
# 4. Portable .tar.xz
# 5. .AppImage
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VERSION="${1:-$(grep -m1 '^version' "${ROOT_DIR}/Cargo.toml" | sed -E 's/.*"([^"]+)".*/\1/')}"
ARCH_RAW="$(uname -m)"
TARGET_DIR="${CARGO_TARGET_DIR:-${ROOT_DIR}/target}"
BIN_PATH="${BIN_PATH:-${TARGET_DIR}/release/bm-git-client}"
OUT_DIR="${OUT_DIR:-${ROOT_DIR}/dist}"

if [[ ! -x "${BIN_PATH}" ]]; then
    echo "Release binary not found at ${BIN_PATH}" >&2
    echo "Build it first with: cargo build --release --target-dir ${TARGET_DIR}" >&2
    exit 1
fi

case "${ARCH_RAW}" in
    x86_64|amd64)
        DEB_ARCH="amd64"
        RPM_ARCH="x86_64"
        APPIMAGE_ARCH="x86_64"
        ;;
    aarch64|arm64)
        DEB_ARCH="arm64"
        RPM_ARCH="aarch64"
        APPIMAGE_ARCH="aarch64"
        ;;
    *)
        DEB_ARCH="${ARCH_RAW}"
        RPM_ARCH="${ARCH_RAW}"
        APPIMAGE_ARCH="${ARCH_RAW}"
        ;;
esac

mkdir -p "${OUT_DIR}"
STAGE_DIR="$(mktemp -d)"
trap 'rm -rf "${STAGE_DIR}"' EXIT

# 1. Fedora (.rpm)
if command -v rpmbuild >/dev/null 2>&1; then
    RPM_TOP="${STAGE_DIR}/rpmbuild"
    mkdir -p "${RPM_TOP}"/{BUILD,RPMS,SOURCES,SPECS,SRPMS}

    cat > "${RPM_TOP}/SPECS/bm-git-client.spec" <<EOF
%global debug_package %{nil}
Name:           bm-git-client
Version:        ${VERSION}
Release:        1%{?dist}
Summary:        Fast, simple, cross-platform graphical Git client written in Rust
License:        AGPL-3.0-or-later
URL:            https://github.com/dabzse/BM-GitClient
Requires:       openssl-libs, zlib, libxcb, libxkbcommon, mesa-libGL, gtk3, git, curl

%description
BM::GitClient is a fast, simple graphical Git client written in Rust using
egui/eframe and libgit2, inspired by Gittyup and GitKraken.

%install
mkdir -p %{buildroot}%{_bindir}
mkdir -p %{buildroot}%{_datadir}/applications
mkdir -p %{buildroot}%{_datadir}/icons/hicolor/scalable/apps
mkdir -p %{buildroot}%{_licensedir}/%{name}
install -m 755 "${BIN_PATH}" %{buildroot}%{_bindir}/bm-git-client
install -m 644 "${ROOT_DIR}/assets/bm-git-client.desktop" %{buildroot}%{_datadir}/applications/bm-git-client.desktop
install -m 644 "${ROOT_DIR}/assets/bm-git-client.svg" %{buildroot}%{_datadir}/icons/hicolor/scalable/apps/bm-git-client.svg
install -m 644 "${ROOT_DIR}/LICENSE.md" %{buildroot}%{_licensedir}/%{name}/LICENSE.md
[[ -f "${ROOT_DIR}/LICENSE" ]] && install -m 644 "${ROOT_DIR}/LICENSE" %{buildroot}%{_licensedir}/%{name}/LICENSE

%files
%{_bindir}/bm-git-client
%{_datadir}/applications/bm-git-client.desktop
%{_datadir}/icons/hicolor/scalable/apps/bm-git-client.svg
%{_licensedir}/%{name}/LICENSE.md
%{_licensedir}/%{name}/LICENSE
EOF

    rpmbuild -bb \
        --define "_topdir ${RPM_TOP}" \
        --target "${RPM_ARCH}" \
        "${RPM_TOP}/SPECS/bm-git-client.spec"
    find "${RPM_TOP}/RPMS" -name '*.rpm' -exec cp {} "${OUT_DIR}/" \;
    echo "Created RPM in ${OUT_DIR}"
else
    echo "Skipping .rpm (rpmbuild not found)"
fi

# 2. Debian / Linux Mint / Ubuntu (.deb)
if command -v dpkg-deb >/dev/null 2>&1; then
    DEB_ROOT="${STAGE_DIR}/deb-root"
    mkdir -p \
        "${DEB_ROOT}/DEBIAN" \
        "${DEB_ROOT}/usr/bin" \
        "${DEB_ROOT}/usr/share/applications" \
        "${DEB_ROOT}/usr/share/icons/hicolor/scalable/apps" \
        "${DEB_ROOT}/usr/share/doc/bm-git-client"

    install -m 755 "${BIN_PATH}" "${DEB_ROOT}/usr/bin/bm-git-client"
    install -m 644 "${ROOT_DIR}/assets/bm-git-client.desktop" "${DEB_ROOT}/usr/share/applications/bm-git-client.desktop"
    install -m 644 "${ROOT_DIR}/assets/bm-git-client.svg" "${DEB_ROOT}/usr/share/icons/hicolor/scalable/apps/bm-git-client.svg"
    install -m 644 "${ROOT_DIR}/LICENSE.md" "${DEB_ROOT}/usr/share/doc/bm-git-client/LICENSE.md"
    [[ -f "${ROOT_DIR}/LICENSE" ]] && install -m 644 "${ROOT_DIR}/LICENSE" "${DEB_ROOT}/usr/share/doc/bm-git-client/LICENSE"

    cat > "${DEB_ROOT}/DEBIAN/control" <<EOF
Package: bm-git-client
Version: ${VERSION}
Section: vcs
Priority: optional
Architecture: ${DEB_ARCH}
Maintainer: Mihaly Nyilas
Depends: libc6, libgcc-s1, libssl3 | libssl1.1, zlib1g, libxcb1, libxkbcommon0, libgl1, libgtk-3-0, git, curl
Homepage: https://github.com/dabzse/BM-GitClient
Description: Fast, simple, cross-platform graphical Git client written in Rust
 BM::GitClient is an open-source graphical Git client using egui/eframe and libgit2,
 inspired by Gittyup and GitKraken.
EOF

    DEB_OUT="${OUT_DIR}/bm-git-client_${VERSION}_${DEB_ARCH}.deb"
    dpkg-deb --root-owner-group --build "${DEB_ROOT}" "${DEB_OUT}"
    echo "Created ${DEB_OUT}"
else
    echo "Skipping .deb (dpkg-deb not found)"
fi

# 3. Standard .tar.xz
STD_NAME="bm-git-client-${VERSION}-linux-${ARCH_RAW}"
STD_DIR="${STAGE_DIR}/${STD_NAME}"
mkdir -p "${STD_DIR}/assets" "${STD_DIR}/scripts"
install -m 755 "${BIN_PATH}" "${STD_DIR}/bm-git-client"
install -m 644 "${ROOT_DIR}/assets/bm-git-client.desktop" "${STD_DIR}/assets/"
install -m 644 "${ROOT_DIR}/assets/bm-git-client.svg" "${STD_DIR}/assets/"
install -m 755 "${ROOT_DIR}/scripts/install-desktop.sh" "${STD_DIR}/scripts/"
install -m 644 "${ROOT_DIR}/LICENSE.md" "${STD_DIR}/"
[[ -f "${ROOT_DIR}/LICENSE" ]] && install -m 644 "${ROOT_DIR}/LICENSE" "${STD_DIR}/"
[[ -f "${ROOT_DIR}/README.md" ]] && install -m 644 "${ROOT_DIR}/README.md" "${STD_DIR}/"
[[ -f "${ROOT_DIR}/README_hu.md" ]] && install -m 644 "${ROOT_DIR}/README_hu.md" "${STD_DIR}/"

tar -C "${STAGE_DIR}" -cJf "${OUT_DIR}/${STD_NAME}.tar.xz" "${STD_NAME}"
echo "Created ${OUT_DIR}/${STD_NAME}.tar.xz"

# 4. Portable .tar.xz
PORT_NAME="bm-git-client-${VERSION}-linux-${ARCH_RAW}-portable"
PORT_DIR="${STAGE_DIR}/${PORT_NAME}"
mkdir -p "${PORT_DIR}/bm-git-client-data"
install -m 755 "${BIN_PATH}" "${PORT_DIR}/bm-git-client"
printf 'Presence of this file enables BM::GitClient portable config beside the binary.\n' \
    > "${PORT_DIR}/bm-git-client.portable"
install -m 644 "${ROOT_DIR}/LICENSE.md" "${PORT_DIR}/"
[[ -f "${ROOT_DIR}/LICENSE" ]] && install -m 644 "${ROOT_DIR}/LICENSE" "${PORT_DIR}/"
[[ -f "${ROOT_DIR}/README.md" ]] && install -m 644 "${ROOT_DIR}/README.md" "${PORT_DIR}/"
[[ -f "${ROOT_DIR}/README_hu.md" ]] && install -m 644 "${ROOT_DIR}/README_hu.md" "${PORT_DIR}/"

tar -C "${STAGE_DIR}" -cJf "${OUT_DIR}/${PORT_NAME}.tar.xz" "${PORT_NAME}"
echo "Created ${OUT_DIR}/${PORT_NAME}.tar.xz"

# 5. .AppImage
if command -v appimagetool >/dev/null 2>&1 || [[ -n "${APPIMAGETOOL:-}" ]]; then
    TOOL="${APPIMAGETOOL:-appimagetool}"
    APPDIR="${STAGE_DIR}/BM_GitClient.AppDir"
    mkdir -p "${APPDIR}/usr/bin" "${APPDIR}/usr/share/icons/hicolor/scalable/apps"
    install -m 755 "${BIN_PATH}" "${APPDIR}/usr/bin/bm-git-client"
    install -m 644 "${ROOT_DIR}/assets/bm-git-client.desktop" "${APPDIR}/bm-git-client.desktop"
    install -m 644 "${ROOT_DIR}/assets/bm-git-client.svg" "${APPDIR}/bm-git-client.svg"
    install -m 644 "${ROOT_DIR}/assets/bm-git-client.svg" "${APPDIR}/usr/share/icons/hicolor/scalable/apps/bm-git-client.svg"
    ln -sf bm-git-client.svg "${APPDIR}/.DirIcon"

    cat > "${APPDIR}/AppRun" <<'EOF'
#!/usr/bin/env bash
HERE="$(dirname "$(readlink -f "${0}")")"
exec "${HERE}/usr/bin/bm-git-client" "$@"
EOF
    chmod 755 "${APPDIR}/AppRun"

    APPIMAGE_OUT="${OUT_DIR}/BM_GitClient-${VERSION}-${APPIMAGE_ARCH}.AppImage"
    ARCH="${APPIMAGE_ARCH}" APPIMAGE_EXTRACT_AND_RUN=1 "${TOOL}" "${APPDIR}" "${APPIMAGE_OUT}"
    chmod 755 "${APPIMAGE_OUT}"
    echo "Created ${APPIMAGE_OUT}"
else
    echo "Skipping .AppImage (appimagetool not found)"
fi
