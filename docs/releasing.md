# Releasing

For maintainers. A release is a signed and notarised `.dmg` of Iridian on [GitHub Releases](https://github.com/esaiaswestberg/iridian/releases). See [ADR-0024](adr/0024-packaging.md) for why it is done this way.

## Keys

Nobody else needs them, and they never go in the repository, a log or a chat.

| What | Where it comes from | On a Mac | In GitHub |
| --- | --- | --- | --- |
| Developer ID Application certificate | developer.apple.com → Certificates | Login keychain | `APPLE_CERTIFICATE` (the `.p12` in base64), `APPLE_CERTIFICATE_PASSWORD` |
| App Store Connect API key, for notarising | App Store Connect → Users and Access → Integrations → Team Keys, with the Developer role | `notarytool` profile `iridian-notary` | `APPLE_API_KEY` (the contents of the `.p8`), `APPLE_API_KEY_ID`, `APPLE_API_ISSUER` |
| The updater's key, which signs updates | `pnpm tauri signer generate` (below) | A file outside the repository, such as `~/.tauri/iridian.key` | `TAURI_SIGNING_PRIVATE_KEY` (the contents of the file), `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` |

The updater's **public** key is in the repository, as `app/src-tauri/updater.pub`, and built into the app: it refuses every update that this key did not sign. A build without it cannot be updated. Losing the private key means that the apps that are out there can no longer be updated, so keep a copy somewhere safe.

The secrets belong to the GitHub environment `release`, which only tags `v*` may use. Workflows for pull requests never run in it, so code from forks cannot reach them.

### On a Mac

```bash
xcrun notarytool store-credentials iridian-notary --key ~/Downloads/AuthKey_KEYID.p8 --key-id KEYID --issuer ISSUER-UUID
```

Then delete the `.p8` from Downloads, or keep it somewhere safe: Apple only lets you download it once.

### The updater's key

```bash
cd app && pnpm tauri signer generate -w ~/.tauri/iridian.key
```

It asks for a password. Then commit `~/.tauri/iridian.key.pub` as `app/src-tauri/updater.pub`.

### In GitHub

```bash
gh api -X PUT repos/esaiaswestberg/iridian/environments/release -F "deployment_branch_policy[protected_branches]=false" -F "deployment_branch_policy[custom_branch_policies]=true"
```

```bash
gh api -X POST repos/esaiaswestberg/iridian/environments/release/deployment-branch-policies -f name='v*' -f type=tag
```

Export the certificate from Keychain Access as a `.p12` with a password, then, each of these asks for the value:

```bash
base64 -i Certificates.p12 | gh secret set APPLE_CERTIFICATE --env release
```

```bash
gh secret set APPLE_CERTIFICATE_PASSWORD --env release
```

```bash
gh secret set APPLE_API_KEY --env release < AuthKey_KEYID.p8
```

```bash
gh secret set APPLE_API_KEY_ID --env release
```

```bash
gh secret set APPLE_API_ISSUER --env release
```

```bash
gh secret set TAURI_SIGNING_PRIVATE_KEY --env release < ~/.tauri/iridian.key
```

```bash
gh secret set TAURI_SIGNING_PRIVATE_KEY_PASSWORD --env release
```

Delete the `.p12` afterwards.

## Where it is built

On GitHub's macOS runners, never on [our own](runners.md): `codesign` does not work in a service with nobody logged in, and so the signing keys never come onto that Mac. When GitHub's macOS runners are backed up, a release waits for them.

## Building one on a Mac

```bash
APPLE_SIGNING_IDENTITY="Developer ID Application: Low-Stack Technologies (8E8QP6TX89)" NOTARY_PROFILE=iridian-notary scripts/package-macos.sh
```

With `TAURI_SIGNING_PRIVATE_KEY_PATH=~/.tauri/iridian.key` it also makes the update: `Iridian_X.Y.Z_universal.app.tar.gz`, its `.sig`, and `latest.json`, which the app reads from the latest release on GitHub. It needs the Rust targets `aarch64-apple-darwin` and `x86_64-apple-darwin`. Without `NOTARY_PROFILE` it is only signed, and without `APPLE_SIGNING_IDENTITY` not even that. Everything ends up in `target/release-macos/`.

To check that Gatekeeper accepts it as if it had been downloaded:

```bash
xattr -w com.apple.quarantine "0081;$(printf %x $(date +%s));Safari;" target/release-macos/Iridian_*.dmg && spctl --assess --type open --context context:primary-signature -v target/release-macos/Iridian_*.dmg
```

## Releasing

1. `node scripts/set-version.js X.Y.Z` sets the version of the app and of the npm packages, which have to be the same: fixture packages are checked against the SDK's version. Then `cargo update --workspace` for `Cargo.lock`, and merge that.
2. Tag the merge `vX.Y.Z` and push the tag. The Release workflow builds, signs and notarises, and makes a **draft** release with the `.dmg` and the update.
3. Check the draft, and publish it. Apps find the update once it is the latest release: drafts and pre-releases are never offered.
4. Run the **npm** workflow with the tag, first as it is (a dry run), then with **publish** ticked.
5. Run the **API reference** workflow with the tag. It puts the reference on GitHub Pages.

## npm and the API reference

`@iridian-dmx/sdk`, `@iridian-dmx/fixtures-generic` and `@iridian-dmx/create` are published by the **npm** workflow, which npm trusts by itself ([trusted publishing](https://docs.npmjs.com/trusted-publishers)), so there is no npm token to keep. Once, before the first release:

1. On npmjs.com, create the organisation `iridian-dmx`.
2. Publish each package once by hand from your own Mac, as trusted publishing can only be set up for a package that exists: `pnpm -r build`, then in each of `packages/sdk`, `packages/fixtures-generic` and `packages/create`, `pnpm pack` and `npm publish <the .tgz> --access public --provenance=false` (provenance can only be made in CI).
3. For each package, under **Settings → Trusted publishing** on npmjs.com, add GitHub Actions with the repository `esaiaswestberg/iridian`, the workflow `npm.yml` and the environment `npm`.
4. Create the environment: `gh api -X PUT repos/esaiaswestberg/iridian/environments/npm`. Add yourself as a required reviewer in its settings if every publish should wait for your approval.

The API reference is made with `pnpm api` into `target/api`. For GitHub Pages, once: **Settings → Pages → Source: GitHub Actions**.

## Testing an update

On this Mac, without publishing anything: build two versions with a key made for the test, and serve them on 127.0.0.1.

```bash
pnpm --dir app tauri signer generate --ci -p test -w /tmp/iridian-test.key
```

```bash
export TAURI_SIGNING_PRIVATE_KEY_PATH=/tmp/iridian-test.key TAURI_SIGNING_PRIVATE_KEY_PASSWORD=test IRIDIAN_UPDATER_PUBKEY="$(cat /tmp/iridian-test.key.pub)" IRIDIAN_UPDATE_ENDPOINT=http://127.0.0.1:8765/latest.json IRIDIAN_UPDATE_BASE=http://127.0.0.1:8765
```

Build `1.0.0-test.1` with `scripts/package-macos.sh 1.0.0-test.1`, install it, then build `1.0.0-test.2` and serve `target/release-macos/` with `python3 -m http.server 8765 --bind 127.0.0.1`. Iridian finds the update within a minute of starting, or when looking for updates is turned on in the settings.
