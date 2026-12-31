#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
if [[ $(uname -s) != Darwin ]]; then echo "Run on macOS with Rust and Xcode installed." >&2; exit 1; fi
xcode-select -p
rustc --version
cargo test --locked --features ui-test
cargo build --locked --release
app="target/Vulpin.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp docs/brand/vulpin/Vulpin.icns "$app/Contents/Resources/Vulpin.icns"
cp target/release/vulpin "$app/Contents/MacOS/vulpin"
cat > "$app/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>vulpin</string>
<key>CFBundleIdentifier</key><string>dev.vulpin.local</string>
<key>CFBundleName</key><string>Vulpin</string>
<key>CFBundleDisplayName</key><string>Vulpin</string>
<key>CFBundleIconFile</key><string>Vulpin.icns</string>
<key>CFBundleVersion</key><string>1</string>
<key>CFBundleShortVersionString</key><string>0.1.0</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
PLIST
plutil -lint "$app/Contents/Info.plist"
codesign --force --sign - "$app"
codesign --verify --strict "$app"
echo "Built $app"
if [[ ${1:-} != --build-only ]]; then
  open -n "$app" --args "$PWD/examples/learning"
fi
