# ADR-0024: One universal app, signed and notarised by a script

- **Status:** Accepted
- **Date:** 2026-12-09

## Context

Iridian has to install like any Mac app: a `.dmg` that Gatekeeper accepts when it comes from the internet, for Apple Silicon and Intel Macs ([ADR-0009](0009-macos-first.md)). That means a Developer ID signature with the hardened runtime, and notarisation. It must work offline once installed, and the same steps must run on a developer's Mac, where the keys are in the keychain, and in CI, where they are secrets.

## Options considered

1. **Tauri signs and notarises everything.** It reads the notarisation key from a file or an Apple ID password from the environment, not from a `notarytool` keychain profile, and it notarises the `.app` but builds the `.dmg` from it afterwards.
2. **Tauri builds and signs the app; a script notarises and makes the `.dmg`** with `notarytool`, `stapler` and `hdiutil`. Keys stay in a keychain both on a Mac and in CI.
3. **Two apps, one per kind of Mac.** Smaller downloads, but two of everything to test, publish and update.

## Decision

Option 2, with one universal app. [`scripts/package-macos.sh`](../../scripts/package-macos.sh) builds `universal-apple-darwin`, which Tauri signs with `APPLE_SIGNING_IDENTITY`, the bundled TypeScript compiler included; then it notarises and staples the app, puts it in a `.dmg`, and signs, notarises and staples that. The release workflow runs the same script, with the keys in a keychain of its own that it deletes afterwards.

The hardened runtime allows only what Iridian needs ([`Entitlements.plist`](../../app/src-tauri/Entitlements.plist)):

- `cs.allow-jit`, as V8 compiles the show's code.
- `device.audio-input`, for timecode and music from audio inputs. macOS asks the user the first time.

Iridian is not sandboxed, so USB-DMX interfaces (IOKit), MIDI (CoreMIDI) and the network need no entitlements. macOS asks once before Iridian uses the local network, with the text of `NSLocalNetworkUsageDescription`.

The TypeScript compiler is bundled for both kinds of Mac (`lipo`), which is why pnpm installs both (`supportedArchitectures` in `pnpm-workspace.yaml`). The app needs macOS 14, whose WebKit has everything the window uses, such as popovers.

## Consequences

- Twice the size of an app for one kind of Mac (about 2 × the Rust and V8 code).
- Intel Macs are built for, but not tested by us: there are none to test on. The Intel half runs under Rosetta on Apple Silicon, which is a partial check.
- Releasing needs the keys described in [Releasing](../releasing.md).
