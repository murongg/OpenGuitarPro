#!/bin/sh
set -eu
app="${1:-dist/OpenGuitarPro.app}"
contents="$app/Contents"
plist="$contents/Info.plist"
plutil -lint "$plist"
test "$(plutil -extract CFBundleIdentifier raw "$plist")" = org.openguitarpro.editor
test "$(plutil -extract CFBundleShortVersionString raw "$plist")" = "$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml)"
test -s "$contents/Resources/OpenGuitarPro.icns"
for ext in gp gp3 gp4 gp5 gpx; do
  plutil -extract CFBundleDocumentTypes.0.CFBundleTypeExtensions json -o - "$plist" | grep -q '"'"$ext"'"'
done
for ext in musicxml mxl; do
  plutil -extract CFBundleDocumentTypes.1.CFBundleTypeExtensions json -o - "$plist" | grep -q '"'"$ext"'"'
done
for ext in mid midi; do
  plutil -extract CFBundleDocumentTypes.2.CFBundleTypeExtensions json -o - "$plist" | grep -q '"'"$ext"'"'
done
binary="$contents/MacOS/OpenGuitarPro"
test "$(dwarfdump --uuid "$binary" | cut -d' ' -f2)" = "$(dwarfdump --uuid target/release/open-guitar-pro | cut -d' ' -f2)"
codesign --verify --deep --strict --verbose=2 "$app"
codesign -dv --verbose=4 "$app" 2>&1 |grep -q 'flags=.*runtime'
if [ "${OGP_ADHOC:-0}" != 1 ]; then
  codesign -dv --verbose=4 "$app" 2>&1|grep -q '^Authority=Developer ID Application:'
fi
test_dir=$(mktemp -d "$PWD/target/quit.XXXXXX")
trap 'rm -f "$test_dir/test-quit" && rmdir "$test_dir"' EXIT
clang -fobjc-arc -framework AppKit tests/quit.m src/sheet/pinch.m -o "$test_dir/test-quit"
"$test_dir/test-quit"
echo "App verification passed"
