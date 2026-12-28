#!/bin/sh
set -eu
cd "$(dirname "$0")"
cargo build --locked --release
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml)
mkdir -p dist target
work=$(mktemp -d "$PWD/target/package.XXXXXX")
image="$work/image"
app="$image/OpenGuitarPro.app"
contents="$app/Contents"
mkdir -p "$contents/MacOS" "$contents/Resources" "$work/App.iconset"
swift icon.swift "$work/App.iconset"
iconutil -c icns -o "$contents/Resources/OpenGuitarPro.icns" "$work/App.iconset"
for name in cecilia-core cecilia-audio cecilia-engrave cecilia-formats; do
    cp "vendor/$name/LICENSE-MIT" "$contents/Resources/$name-LICENSE.txt"
done
cp vendor/cecilia-engrave/fonts/OFL-*.txt "$contents/Resources/"
cp target/release/open-guitar-pro "$contents/MacOS/OpenGuitarPro"
cat > "$contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleName</key><string>OpenGuitarPro</string>
<key>CFBundleIdentifier</key><string>org.openguitarpro.editor</string>
<key>CFBundleExecutable</key><string>OpenGuitarPro</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleShortVersionString</key><string>$version</string>
<key>CFBundleVersion</key><string>2</string>
<key>CFBundleIconFile</key><string>OpenGuitarPro.icns</string>
<key>NSHighResolutionCapable</key><true/>
<key>CFBundleDocumentTypes</key><array><dict>
<key>CFBundleTypeName</key><string>Guitar Pro Score</string>
<key>CFBundleTypeRole</key><string>Editor</string>
<key>LSHandlerRank</key><string>Alternate</string>
<key>CFBundleTypeExtensions</key><array>
<string>gp</string><string>gpx</string><string>gp5</string><string>gp4</string><string>gp3</string>
</array></dict><dict>
<key>CFBundleTypeName</key><string>MusicXML</string>
<key>CFBundleTypeRole</key><string>Viewer</string>
<key>LSHandlerRank</key><string>Alternate</string>
<key>CFBundleTypeExtensions</key><array>
<string>musicxml</string><string>mxl</string>
</array></dict><dict>
<key>CFBundleTypeName</key><string>MIDI</string>
<key>CFBundleTypeRole</key><string>Viewer</string>
<key>LSHandlerRank</key><string>Alternate</string>
<key>CFBundleTypeExtensions</key><array>
<string>mid</string><string>midi</string>
</array></dict></array>
</dict></plist>
PLIST
# Local signing only. Never send an archive or request a network timestamp here.
identity="${OGP_IDENTITY:-}"
if [ "${OGP_ADHOC:-0}" = 1 ]; then
    identity=-
elif [ -z "$identity" ]; then
    identity=$(security find-identity -v -p codesigning | awk '/"Developer ID Application:/ {print $2}')
    if [ "$(printf '%s\n' "$identity" | grep -c .)" != 1 ]; then
        echo 'Set OGP_IDENTITY to one Developer ID Application identity, or use OGP_ADHOC=1 for development.' >&2
        exit 1
    fi
fi
codesign --force --options runtime --timestamp=none --sign "$identity" "$app"
sh verify-macos.sh "$app"
ln -s /Applications "$image/Applications"
name="OpenGuitarPro-$version-$(uname -m).dmg"
hdiutil create -quiet -format UDZO -volname "OpenGuitarPro $version" -srcfolder "$image" "$work/$name"
codesign --force --timestamp=none --sign "$identity" "$work/$name"
codesign --verify --strict "$work/$name"
hdiutil verify -quiet "$work/$name"
# Preserve the running process's mapped executable and keep the previous package on failure.
if [ -d dist/OpenGuitarPro.app ]; then mv dist/OpenGuitarPro.app "$work/previous.app"; fi
if ! mv "$app" dist/OpenGuitarPro.app; then
    if [ -d "$work/previous.app" ]; then mv "$work/previous.app" dist/OpenGuitarPro.app; fi
    exit 1
fi
mv "$work/$name" "dist/$name"
(cd dist && shasum -a 256 "$name" > "$name.sha256")
echo "dist/$name"
