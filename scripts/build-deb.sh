#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

APP_ID="com.flynn.MakeTheHomeWork"
NAME="makethehomework"
VERSION="$(sed -n "s/^version = \"\(.*\)\"/\1/p" Cargo.toml | head -1)"
ARCH="$(dpkg --print-architecture)"
DIST_DIR="$ROOT/dist"
STAGE="$(mktemp -d)"
BUILD_DIR="$ROOT/_build-deb"

cleanup() { rm -rf "$STAGE"; }
trap cleanup EXIT

echo "==> Building $NAME $VERSION ($ARCH)"

# Configure & build (release)
if [ ! -d "$BUILD_DIR" ]; then
  meson setup "$BUILD_DIR" --buildtype=release --prefix=/usr
else
  meson setup "$BUILD_DIR" --buildtype=release --prefix=/usr --reconfigure
fi
meson compile -C "$BUILD_DIR"

# Install into staging dir
DESTDIR="$STAGE" meson install -C "$BUILD_DIR"

BIN="$STAGE/usr/bin/$NAME"
if [ ! -x "$BIN" ]; then
  echo "error: expected binary not found at $BIN" >&2
  exit 1
fi

INSTALLED_SIZE=$(du -sk "$STAGE/usr" | cut -f1)
mkdir -p "$STAGE/DEBIAN"

cat > "$STAGE/DEBIAN/control" <<EOF
Package: $NAME
Version: $VERSION
Section: utils
Priority: optional
Architecture: $ARCH
Maintainer: Flynn Sandridge <FlynnTheCat2026@Hotmail.com>
Installed-Size: $INSTALLED_SIZE
Depends: libgtk-4-1 (>= 4.12), libadwaita-1-0 (>= 1.5), libsqlite3-0, dconf-gsettings-backend | gsettings-backend
Homepage: https://github.com/cookieoperation/MakeTheHomeWork
Description: GNOME app to track homework and projects by class
 Make The Homework is a GNOME application that helps you track homework
 and projects for every class. It records due dates, pages, difficulty,
 estimated time, and where to find assignments, with notifications for
 upcoming work.
EOF

cat > "$STAGE/DEBIAN/postinst" <<'EOF'
#!/bin/sh
set -e
if [ "$1" = "configure" ]; then
  if command -v glib-compile-schemas >/dev/null 2>&1; then
    glib-compile-schemas /usr/share/glib-2.0/schemas || true
  fi
  if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database -q /usr/share/applications || true
  fi
  if command -v gtk4-update-icon-cache >/dev/null 2>&1; then
    gtk4-update-icon-cache -q -t -f /usr/share/icons/hicolor || true
  fi
fi
exit 0
EOF

cat > "$STAGE/DEBIAN/postrm" <<'EOF'
#!/bin/sh
set -e
if [ "$1" = "remove" ] || [ "$1" = "purge" ]; then
  if command -v glib-compile-schemas >/dev/null 2>&1; then
    glib-compile-schemas /usr/share/glib-2.0/schemas || true
  fi
  if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database -q /usr/share/applications || true
  fi
  if command -v gtk4-update-icon-cache >/dev/null 2>&1; then
    gtk4-update-icon-cache -q -t -f /usr/share/icons/hicolor || true
  fi
fi
exit 0
EOF
chmod 0755 "$STAGE/DEBIAN/postinst" "$STAGE/DEBIAN/postrm"

mkdir -p "$DIST_DIR"
OUT="$DIST_DIR/${NAME}_${VERSION}_${ARCH}.deb"
rm -f "$DIST_DIR"/${NAME}_*.deb
dpkg-deb --build --root-owner-group "$STAGE" "$OUT"

echo "==> Built: $OUT"
dpkg-deb --info "$OUT"
