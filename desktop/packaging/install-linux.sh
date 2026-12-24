#!/bin/sh
set -eu
out=$(CDPATH= cd -- "$(dirname "$0")" && pwd)
data="$HOME/.local/share"
if [ -n "${XDG_DATA_HOME:-}" ]; then data="$XDG_DATA_HOME"; fi
mkdir -p "$HOME/.local/bin" "$data/applications" "$data/icons/hicolor/scalable/apps"
install -m 755 "$out/huddlemux-desktop" "$HOME/.local/bin/huddlemux-desktop"
install -m 644 "$out/huddlemux.svg" "$data/icons/hicolor/scalable/apps/huddlemux.svg"
while IFS= read -r line; do
    if [ "$line" = 'Exec=huddlemux-desktop' ]; then
        printf 'Exec="%s/.local/bin/huddlemux-desktop"\n' "$HOME"
    else
        printf '%s\n' "$line"
    fi
done < "$out/huddlemux-desktop.desktop" > "$data/applications/huddlemux-desktop.desktop"
