#!/usr/bin/env bash
# Build Reders and install it for the current user (binary + app launcher entry).
set -euo pipefail
cd "$(dirname "$0")"
cargo build --release
install -Dm755 target/release/reders "$HOME/.local/bin/reders"
install -Dm644 assets/logo.svg "$HOME/.local/share/icons/hicolor/scalable/apps/reders.svg"
for s in 64 128 256 512; do
  install -Dm644 "assets/logo-$s.png" "$HOME/.local/share/icons/hicolor/${s}x${s}/apps/reders.png"
done
install -Dm644 /dev/stdin "$HOME/.local/share/applications/reders.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Reders
GenericName=E-book Reader
Comment=Minimal black & white library and reader
Exec=$HOME/.local/bin/reders %F
Icon=reders
Terminal=false
Categories=Office;Viewer;Literature;
MimeType=application/epub+zip;application/pdf;application/x-fictionbook+xml;application/vnd.comicbook+zip;text/plain;text/markdown;
StartupWMClass=reders
DESKTOP
command -v update-desktop-database >/dev/null && update-desktop-database "$HOME/.local/share/applications" || true
echo "Installed: ~/.local/bin/reders (launch 'Reders' from your app launcher)"
