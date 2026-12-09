# Releasing

For maintainers. A release is a signed and notarised `.dmg` of Iridian on [GitHub Releases](https://github.com/esaiaswestberg/iridian/releases). See [ADR-0024](adr/0024-packaging.md) for why it is done this way.

## Keys

Nobody else needs them, and they never go in the repository, a log or a chat.

| What | Where it comes from | On a Mac | In GitHub |
| --- | --- | --- | --- |
| Developer ID Application certificate | developer.apple.com → Certificates | Login keychain | `APPLE_CERTIFICATE` (the `.p12` in base64), `APPLE_CERTIFICATE_PASSWORD` |
| App Store Connect API key, for notarising | App Store Connect → Users and Access → Integrations → Team Keys, with the Developer role | `notarytool` profile `iridian-notary` | `APPLE_API_KEY` (the contents of the `.p8`), `APPLE_API_KEY_ID`, `APPLE_API_ISSUER` |

The secrets belong to the GitHub environment `release`, which only tags `v*` may use. Workflows for pull requests never run in it, so code from forks cannot reach them.

### On a Mac

```bash
xcrun notarytool store-credentials iridian-notary --key ~/Downloads/AuthKey_KEYID.p8 --key-id KEYID --issuer ISSUER-UUID
```

Then delete the `.p8` from Downloads, or keep it somewhere safe: Apple only lets you download it once.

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

Delete the `.p12` afterwards.

## Building one on a Mac

```bash
APPLE_SIGNING_IDENTITY="Developer ID Application: Low-Stack Technologies (8E8QP6TX89)" NOTARY_PROFILE=iridian-notary scripts/package-macos.sh
```

It needs the Rust targets `aarch64-apple-darwin` and `x86_64-apple-darwin`. Without `NOTARY_PROFILE` it is only signed, and without `APPLE_SIGNING_IDENTITY` not even that. Everything ends up in `target/release-macos/`.

To check that Gatekeeper accepts it as if it had been downloaded:

```bash
xattr -w com.apple.quarantine "0081;$(printf %x $(date +%s));Safari;" target/release-macos/Iridian_*.dmg && spctl --assess --type open --context context:primary-signature -v target/release-macos/Iridian_*.dmg
```

## Releasing

1. Set the version in `Cargo.toml` (`[workspace.package]`) and `Cargo.lock` (`cargo check` does that), and merge that.
2. Tag the merge `vX.Y.Z` and push the tag. The Release workflow builds, signs and notarises, and makes a **draft** release with the `.dmg`.
3. Check the draft, and publish it.
