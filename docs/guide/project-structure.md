# Project structure

A project is a plain folder. Everything that defines the show is text and belongs in version control. Machine-local state does not.

```
my-show/
├── iridian.json          # manifest (committed)
├── package.json          # npm dependencies: SDK typings, fixture packages (committed)
├── tsconfig.json         # generated, can be customised (committed)
├── src/                  # show code (committed)
├── fixtures/             # imported/converted fixture definitions (committed)
├── assets/               # audio tracks, venue models (committed or LFS)
└── .iridian/             # local, gitignored
    ├── state.json        # persisted control values
    ├── sacn-cid          # identifies this machine's sACN streams
    ├── cache/            # transpiled code, converted GDTF models
    └── logs/
```

## `iridian.json`

| Key | Type | Description |
|---|---|---|
| `name` | string | Show name |
| `sdk` | semver range | SDK version the project targets |
| `entry` | path | Entry module, default `src/main.ts` |
| `frameRate` | number | Engine and output rate in Hz, default `44` |
| `outputs` | array | Output configuration, see [Outputs](outputs.md) |
| `inputs` | object | MIDI/OSC device aliases, see [Inputs](inputs.md) |
| `fixtureLibraries` | array | Extra fixture library sources |
| `persistState` | boolean | Default `true`. Set to `false` to always start from code defaults |

Machine-specific overrides (e.g. which USB device or which network interface) go in `.iridian/local.json` with the same shape. That file is merged on top of the manifest and is not committed. Objects are merged key by key, `null` removes a key, and lists such as `outputs` are replaced as a whole.

For autocomplete and error checking in your editor, add this to `iridian.json`:

```json
"$schema": "https://raw.githubusercontent.com/esaiaswestberg/iridian/main/packages/sdk/iridian.schema.json"
```

## Entry and modules

Iridian evaluates `entry`, and everything it imports, as one module graph. Declarations (`fixture()`, `group()`, `surface()`, `cueStack()`, ...) register with the show as they execute. Declaring two things with the same `id` is an error.

Imports can use:

- relative paths (`./rig`),
- `@iridian/sdk` and `@iridian/fixtures-generic` (provided by the app; `package.json` is only for typings),
- fixture packages installed into `node_modules` (`@iridian/fixtures-*` or any package following the [package format](fixture-libraries.md#iridian-fixture-packages)),
- definitions in `fixtures/` via `@fixtures/...`.

Arbitrary npm packages are allowed if they are pure JavaScript with no Node built-ins. The runtime does not provide `fs`, `net` or other Node APIs. See [Scripting runtime](../architecture/scripting-runtime.md).

## State persistence

Control values (faders, toggle buttons, encoders, XY pads) are written to `.iridian/state.json` on change (debounced) and restored on launch and on reload. Turn this off for one control with `persist: false`, or for the whole project with `persistState: false`. When a control's declared `range` changes, a persisted value outside it is clamped.
