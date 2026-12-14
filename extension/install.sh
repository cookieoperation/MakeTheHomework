#!/usr/bin/env bash
# Manual copy of the panel extension. Normally the app installs and enables
# the extension by itself on first launch, so this script is only useful for
# development or recovery.
set -euo pipefail

UUID="makethehomework@flynn"
SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
DEST="${XDG_DATA_HOME:-$HOME/.local/share}/gnome-shell/extensions/$UUID"

mkdir -p "$DEST"
install -m 644 "$SCRIPT_DIR/metadata.json" "$DEST/metadata.json"
install -m 644 "$SCRIPT_DIR/extension.js" "$DEST/extension.js"
install -m 644 "$SCRIPT_DIR/stylesheet.css" "$DEST/stylesheet.css"

echo "Copied Make The Homework panel extension to:"
echo "  $DEST"

if gnome-extensions enable "$UUID" 2>/dev/null; then
  echo "The extension is enabled."
else
  echo
  echo "GNOME Shell only discovers new extensions when a session starts."
  echo "Log out and back in, then run:"
  echo "  gnome-extensions enable $UUID"
fi
