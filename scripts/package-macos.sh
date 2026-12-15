#!/bin/bash
# Builds Iridian.app for Apple Silicon and Intel Macs, signs and notarises it, and puts it in a .dmg that is
# signed and notarised as well. Also makes what the updater downloads, if it can sign that.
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
#   TAURI_SIGNING_PRIVATE_KEY_PATH (or TAURI_SIGNING_PRIVATE_KEY), TAURI_SIGNING_PRIVATE_KEY_PASSWORD
#                            The updater's key. Without it, there is nothing for the updater.
#   IRIDIAN_UPDATER_PUBKEY   Its public key, if not that in app/src-tauri/updater.pub. An app without one
#                            refuses every update.
#   IRIDIAN_UPDATE_ENDPOINT  Where the app looks for updates, if not on GitHub Releases. For tests.
#   IRIDIAN_UPDATE_BASE      Where the updates are downloaded from, if not the release on GitHub. For tests.
#
# It writes to target/release-macos/.
set -euo pipefail

cd "$(dirname "$0")/.."
# The workspace's, which is the app's.
version=${1:-$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -1)}
out=target/release-macos
rm -rf "$out"
mkdir -p "$out"

pubkey=${IRIDIAN_UPDATER_PUBKEY:-$(cat app/src-tauri/updater.pub 2>/dev/null || true)}
if [ -z "$pubkey" ]; then
  echo "Warning: there is no public key for updates, so this build cannot be updated" >&2
fi
echo "--- Building the iridian command"
# It goes in the app, next to the app's own binary, for AI assistants that start `iridian mcp` (ADR-0027).
# Tauri signs it with the app.
# Tauri looks for one per architecture while it builds, and bundles the universal one.
mkdir -p app/src-tauri/binaries
for arch in aarch64 x86_64; do
  cargo build --release --locked -p iridian-cli --target "$arch-apple-darwin"
  cp "target/$arch-apple-darwin/release/iridian" "app/src-tauri/binaries/iridian-$arch-apple-darwin"
done
lipo -create -output app/src-tauri/binaries/iridian-universal-apple-darwin \
  target/aarch64-apple-darwin/release/iridian target/x86_64-apple-darwin/release/iridian

config=$(VERSION="$version" PUBKEY="$pubkey" node -e '
  const updater = { pubkey: process.env.PUBKEY }
  const endpoint = process.env.IRIDIAN_UPDATE_ENDPOINT
  if (endpoint) {
    updater.endpoints = [endpoint]
    // Only to test with a server on this Mac.
    updater.dangerousInsecureTransportProtocol = /^http:\/\/(127\.0\.0\.1|localhost)[:/]/.test(endpoint)
  }
  const bundle = { externalBin: ["binaries/iridian"] }
  console.log(JSON.stringify({ version: process.env.VERSION, bundle, plugins: { updater } }))')

echo "--- Building Iridian $version"
# Tauri signs it with APPLE_SIGNING_IDENTITY, everything in it included. It notarises nothing, as the
# APPLE_API_* variables are not set: that is done below, the same way here and in CI.
(
  unset APPLE_API_KEY APPLE_API_ISSUER APPLE_API_KEY_PATH APPLE_ID APPLE_PASSWORD
  # The updater's archive is made below, from the app with its ticket.
  unset TAURI_SIGNING_PRIVATE_KEY TAURI_SIGNING_PRIVATE_KEY_PATH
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

if [ -n "${TAURI_SIGNING_PRIVATE_KEY_PATH:-}${TAURI_SIGNING_PRIVATE_KEY:-}" ]; then
  echo "--- Making the update"
  name="Iridian_${version}_universal.app.tar.gz"
  # From the app with its notarisation ticket, without the attributes of this Mac's files.
  COPYFILE_DISABLE=1 tar -czf "$out/$name" -C "$out" Iridian.app
  # The signature says which version it is for, so that an old one cannot pass for a new one.
  (cd app && pnpm --silent tauri signer sign --app-version "$version" "../$out/$name") >/dev/null
  base=${IRIDIAN_UPDATE_BASE:-https://github.com/esaiaswestberg/iridian/releases/download/v$version}
  node scripts/update-manifest.js "$version" "$base/$name" "$out/$name.sig" >"$out/latest.json"
fi

ls -l "$out"
