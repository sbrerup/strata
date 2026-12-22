#!/bin/sh
# Install the built program for this account, with an entry in the application menu:
#   cargo build --release && sh linux/install.sh
# For everyone: sudo env PREFIX=/usr/local sh linux/install.sh
# To remove Strata, delete bin/strata, share/strata, share/applications/strata.desktop and
# share/icons/hicolor/scalable/apps/strata.svg in ~/.local or that place.
set -eu
cd "$(dirname "$0")/.."
prefix=${PREFIX:-$HOME/.local}
[ -x target/release/strata ] || { echo "Build Strata first. README.md has the commands." >&2; exit 1; }
install -Dm755 target/release/strata "$prefix/bin/strata"
install -Dm644 linux/strata.svg "$prefix/share/icons/hicolor/scalable/apps/strata.svg"
mkdir -p "$prefix/share/strata/skills" "$prefix/share/applications"
cp -R skills/strata "$prefix/share/strata/skills/"
sed "s|@BIN@|$prefix/bin|" linux/strata.desktop > "$prefix/share/applications/strata.desktop"
echo "Installed $prefix/bin/strata"
