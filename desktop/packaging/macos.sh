#!/bin/sh
# Package an existing release build. No installation.
set -eu
cd "$(dirname "$0")/../.."
app="dist/macos/Huddlemux Desktop.app"
contents="$app/Contents"
mkdir -p "$contents/MacOS" "$contents/Resources"
install -m 755 desktop/target/release/huddlemux-desktop "$contents/MacOS/huddlemux-desktop"
version=$(awk -F'"' '/^version = /{print $2;exit}' desktop/Cargo.toml)
cat > "$contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>com.github.deadfellow34.huddlemux</string>
<key>CFBundleName</key><string>Huddlemux Desktop</string>
<key>CFBundleDisplayName</key><string>Huddlemux Desktop</string>
<key>CFBundleExecutable</key><string>huddlemux-desktop</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>$version</string>
<key>CFBundleVersion</key><string>$version</string>
<key>CFBundleDevelopmentRegion</key><string>tr</string>
<key>CFBundleIconFile</key><string>Huddlemux.icns</string>
<key>LSApplicationCategoryType</key><string>public.app-category.developer-tools</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
plutil -lint "$contents/Info.plist"
icons=$(mktemp -d)/Huddlemux.iconset
mkdir -p "$icons"
sips -s format png desktop/packaging/huddlemux.svg --out "$icons/icon_512x512@2x.png" >/dev/null
for px in 16 32 128 256 512; do
    file="$icons/icon_${px}x$px"
    sips -z "$px" "$px" "$icons/icon_512x512@2x.png" --out "$file.png" >/dev/null
    if [ "$px" -ne 512 ]; then
        sips -z "$((2*px))" "$((2*px))" "$icons/icon_512x512@2x.png" --out "$file@2x.png" >/dev/null
    fi
done
iconutil -c icns "$icons" -o "$contents/Resources/Huddlemux.icns"
codesign --force --sign - "$app"
codesign --verify --strict --verbose "$app"
ditto -c -k --keepParent "$app" "dist/macos/Huddlemux-Desktop-arm64.zip"
echo "$app"
# Keep the SSH-only archive usable without installing the desktop app.
cargo build --release --offline --locked
ssh_dir="dist/macos/Huddlemux-SSH"
mkdir -p "$ssh_dir"
install -m 755 target/release/huddlemux desktop/packaging/Huddlemux-SSH.command "$ssh_dir/"
ditto -c -k --keepParent "$ssh_dir" "dist/macos/Huddlemux-SSH-arm64.zip"
