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

## A release runner of your own

GitHub's macOS runners are sometimes backed up for hours. The release workflow can run on a Mac of your own instead, with GitHub's [self-hosted runner](https://docs.github.com/en/actions/hosting-your-own-runners). As the repository is public, keep it to the release job, keep it away from your own files, and only run it while releasing:

- It runs as a standard macOS user of its own, hidden from the login window, which cannot use your keychain. Every local user is in the group `staff`, which can usually open your home folder and read much of it, so close it: `chmod 700 ~`.
- It has only the label `iridian-release`, and none of the default ones (`self-hosted`, `macOS`, `ARM64`), so no other workflow, and no pull request that changes one, can pick it.
- Workflows from pull requests by outside contributors only run once you approve them: Settings → Actions → General, or `gh api -X PUT repos/esaiaswestberg/iridian/actions/permissions/fork-pr-contributor-approval -f approval_policy=all_external_contributors`.
- It only runs the release job, which only runs for tags `v*`; otherwise it waits. Start it by hand for a release, or keep it running whenever the Mac is on (below). Stop it while measuring timing, such as during a soak test.

### Setting it up, once

Make the user. It asks for your password and then for the new user's:

```bash
sudo sysadminctl -addUser runner -fullName "GitHub runner" -password -
```

Hide it from the login window and from Users & Groups:

```bash
sudo dscl . create /Users/runner IsHidden 1
```

`runner` should not appear here, or it is also shown when the Mac starts up with FileVault; if it does, `sudo fdesetup remove -user runner`:

```bash
sudo fdesetup list
```

Open a shell as that user, and stay in it for the rest:

```bash
sudo -iu runner
```

Give it Rust, from the rustup that Homebrew installed:

```bash
echo 'export PATH="/opt/homebrew/opt/rustup/bin:/opt/homebrew/bin:$PATH"' >> ~/.zprofile && source ~/.zprofile && rustup default stable
```

Then on GitHub, under Settings → Actions → Runners → **New self-hosted runner**, choose macOS and ARM64, and run its **Download** commands, but in `~/runners/iridian` rather than in `actions-runner`: `mkdir -p ~/runners/iridian && cd ~/runners/iridian`, then the `curl`, the `shasum` check and `tar`. Other runners can go next to it in `~/runners`. Not in Desktop, Documents or Downloads: macOS keeps a service from opening those. From its **Configure** command, use only the token, in place of `TOKEN` (it is valid for an hour):

```bash
./config.sh --url https://github.com/esaiaswestberg/iridian --token TOKEN --name "$(scutil --get LocalHostName)" --labels iridian-release --no-default-labels --unattended
```

### Using it for a release

Before pushing the tag, start it in a shell as `runner`, and leave that open:

```bash
sudo -iu runner
```

```bash
cd ~/runners/iridian && ./run.sh
```

Then tell the workflow to use it:

```bash
gh variable set RELEASE_RUNNER --body iridian-release
```

Afterwards, stop it with Ctrl-C, and go back to GitHub's runners:

```bash
gh variable delete RELEASE_RUNNER
```

While the variable is set and the runner is not running, a release waits for it.

### Keeping it running

Or let launchd run it whenever the Mac is on, as `runner`, without anyone logged in; it also starts it again if it stops. In this repository, as yourself:

```bash
sudo install -m 644 -o root -g wheel scripts/release-runner.plist /Library/LaunchDaemons/io.github.esaiaswestberg.iridian.release-runner.plist
```

```bash
sudo launchctl bootstrap system /Library/LaunchDaemons/io.github.esaiaswestberg.iridian.release-runner.plist
```

```bash
gh variable set RELEASE_RUNNER --body iridian-release
```

Its output is in `/Users/runner/runners/iridian/runner.log`, and GitHub shows it as Idle under Settings → Actions → Runners. To stop it for a while, such as during a soak test, and to start it again:

```bash
sudo launchctl bootout system/io.github.esaiaswestberg.iridian.release-runner
```

```bash
sudo launchctl bootstrap system /Library/LaunchDaemons/io.github.esaiaswestberg.iridian.release-runner.plist
```

To stop it for good, run the `bootout` command, then `sudo rm /Library/LaunchDaemons/io.github.esaiaswestberg.iridian.release-runner.plist` and `gh variable delete RELEASE_RUNNER`.

### Removing it

Stop it, then `./config.sh remove` as `runner` (with a token from the same page), then `sudo sysadminctl -deleteUser runner`.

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
