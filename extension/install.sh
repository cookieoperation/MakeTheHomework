#!/usr/bin/env bash
set -euo pipefail

UUID="makethehomework@flynn"
SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
DEST="${XDG_DATA_HOME:-$HOME/.local/share}/gnome-shell/extensions/$UUID"

mkdir -p "$DEST"
install -m 644 "$SCRIPT_DIR/metadata.json" "$DEST/metadata.json"
install -m 644 "$SCRIPT_DIR/extension.js" "$DEST/extension.js"
install -m 644 "$SCRIPT_DIR/stylesheet.css" "$DEST/stylesheet.css"

echo "Installed Make The Homework panel extension to:"
echo "  $DEST"
echo
echo "Log out and back in (or restart GNOME Shell), then enable it with:"
echo "  gnome-extensions enable $UUID"
