#!/bin/sh
# linux.sh BINARY [install] builds a portable directory and optionally installs per user.
set -eu
cd "$(dirname "$0")/../.."
out=dist/linux-x64
mkdir -p "$out"
install -m 755 "$1" "$out/huddlemux-desktop"
install -m 644 desktop/packaging/huddlemux.svg "$out/huddlemux.svg"
cat > "$out/huddlemux-desktop.desktop" <<'DESKTOP'
[Desktop Entry]
Type=Application
Name=Huddlemux Desktop
Comment=Yerel geliştirme asistanı
Icon=huddlemux
Exec=huddlemux-desktop
Categories=Development;
Terminal=false
DESKTOP
install -m 755 desktop/packaging/install-linux.sh "$out/install-linux.sh"
if [ "$#" -eq 2 ] && [ "$2" = "install" ]; then
    sh "$out/install-linux.sh"
fi
