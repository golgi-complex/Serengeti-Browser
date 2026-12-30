#!/usr/bin/env sh
# Install the Serengeti icon theme and desktop launcher for the current user.
set -eu
DIR="$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)"
APPS="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
ICONS="${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor"
mkdir -p "$APPS" "$ICONS"
cp -r "$DIR/assets/icons/hicolor/." "$ICONS/"
cat > "$APPS/com.serengeti.browser.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Serengeti
Comment=Serengeti Browser (WebKit + Rust)
Exec="$DIR/scripts/serengeti-webkit.sh" %U
Icon=com.serengeti.browser
Terminal=false
Categories=Network;WebBrowser;
StartupWMClass=com.serengeti.browser
MimeType=text/html;x-scheme-handler/http;x-scheme-handler/https;
DESKTOP
if command -v update-desktop-database >/dev/null 2>&1; then
  update-desktop-database "$APPS" >/dev/null 2>&1 || true
fi
if command -v gtk-update-icon-cache >/dev/null 2>&1; then
  gtk-update-icon-cache "$ICONS" >/dev/null 2>&1 || true
fi
# Also attach the browser icon as file-manager metadata to the launcher and binary.
ICON_URI="file://$DIR/assets/icons/hicolor/256x256/apps/com.serengeti.browser.png"
gio set -t string "$DIR/scripts/serengeti-webkit.sh" metadata::custom-icon "$ICON_URI" >/dev/null 2>&1 || true
if [ -f "$DIR/target/release/serengeti" ]; then
  gio set -t string "$DIR/target/release/serengeti" metadata::custom-icon "$ICON_URI" >/dev/null 2>&1 || true
fi
echo "Installed: $APPS/com.serengeti.browser.desktop"
