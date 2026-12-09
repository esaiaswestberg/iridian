#!/bin/bash
# Builds Iridian.app for Apple Silicon and Intel Macs, signs and notarises it, and puts it in a .dmg that is
# signed and notarised as well.
#
#   scripts/package-macos.sh [version]
#
# The version is that of the Rust workspace, unless another is given, as for tests.
#
# What it needs, in the environment:
#   APPLE_SIGNING_IDENTITY   The Developer ID Application certificate in the keychain, such as
#                            "Developer ID Application: Example (TEAMID1234)". Without it, the app is not
#                            signed and nothing is notarised.
#   NOTARY_PROFILE           The notarytool keychain profile (see docs/releasing.md). Without it, nothing
#                            is notarised.
#   NOTARY_KEYCHAIN          The keychain that has that profile, if not the login keychain.
#
# It writes to target/release-macos/.
set -euo pipefail

cd "$(dirname "$0")/.."
# The workspace's, which is the app's.
version=${1:-$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -1)}
out=target/release-macos
rm -rf "$out"
mkdir -p "$out"

config="{\"version\": \"$version\"}"

echo "--- Building Iridian $version"
# Tauri signs it with APPLE_SIGNING_IDENTITY, everything in it included. It notarises nothing, as the
# APPLE_API_* variables are not set: that is done below, the same way here and in CI.
(
  unset APPLE_API_KEY APPLE_API_ISSUER APPLE_API_KEY_PATH APPLE_ID APPLE_PASSWORD
  cd app && pnpm tauri build --target universal-apple-darwin --bundles app --config "$config"
)
app=target/universal-apple-darwin/release/bundle/macos/Iridian.app
ditto "$app" "$out/Iridian.app"
app=$out/Iridian.app

notarise() {
  echo "--- Notarising $1"
  xcrun notarytool submit "$1" --keychain-profile "$NOTARY_PROFILE" \
    ${NOTARY_KEYCHAIN:+--keychain "$NOTARY_KEYCHAIN"} --wait --timeout 2h |
    tee "$out/notary.log"
  grep -q "status: Accepted" "$out/notary.log"
}

if [ -n "${APPLE_SIGNING_IDENTITY:-}" ]; then
  codesign --verify --deep --strict --verbose=2 "$app"
  if [ -n "${NOTARY_PROFILE:-}" ]; then
    ditto -c -k --keepParent "$app" "$out/Iridian.zip"
    notarise "$out/Iridian.zip"
    rm "$out/Iridian.zip"
    xcrun stapler staple "$app"
  fi
fi

echo "--- Making the .dmg"
dmg="$out/Iridian_${version}_universal.dmg"
staging="$out/dmg"
mkdir "$staging"
ditto "$app" "$staging/Iridian.app"
ln -s /Applications "$staging/Applications"
hdiutil create -volname Iridian -srcfolder "$staging" -fs HFS+ -format UDZO -ov "$dmg" >/dev/null
rm -rf "$staging"
if [ -n "${APPLE_SIGNING_IDENTITY:-}" ]; then
  codesign --sign "$APPLE_SIGNING_IDENTITY" --timestamp "$dmg"
  if [ -n "${NOTARY_PROFILE:-}" ]; then
    notarise "$dmg"
    xcrun stapler staple "$dmg"
    spctl --assess --type open --context context:primary-signature --verbose=2 "$dmg"
    spctl --assess --type execute --verbose=2 "$app"
  fi
fi

ls -l "$out"
