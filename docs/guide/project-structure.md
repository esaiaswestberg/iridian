# Project structure

A project is a plain folder. Everything that defines the show is text and belongs in version control. Machine-local state does not.

```
my-show/
├── iridian.json          # manifest (committed)
├── package.json          # npm dependencies: SDK typings, fixture packages (committed)
├── tsconfig.json         # made by Iridian or npx, can be customised (committed)
├── src/                  # show code (committed)
├── fixtures/             # imported/converted fixture definitions (committed)
├── assets/               # audio tracks, venue models (committed or LFS)
└── .iridian/             # local, gitignored
    ├── types/            # the SDK's typings, for editors
    ├── tsconfig.json     # settings for TypeScript, which the tsconfig.json that Iridian makes extends
    ├── local.json        # machine-specific overrides of iridian.json
    ├── state.json        # persisted control values
    ├── stage.json        # saved cameras and view settings
    └── sacn-cid          # identifies this machine's sACN streams
```

## `iridian.json`

| Key | Type | Description |
|---|---|---|
| `name` | string | Show name |
| `sdk` | semver range | SDK version the project targets (for people: Iridian does not check it) |
| `entry` | path | Entry module, default `src/main.ts` |
| `frameRate` | number | Engine and output rate in Hz, default `44` |
| `outputs` | array | Output configuration, see [Outputs](outputs.md) |
| `inputs` | object | MIDI device aliases, the OSC port, timecode sources and the audio input, see [Inputs](inputs.md) |
| `persistState` | boolean | Default `true`. Set to `false` for controls to start from their defaults whenever the project is opened |

Machine-specific overrides (e.g. which USB device or which network interface) go in `.iridian/local.json` with the same shape. That file is merged on top of the manifest when the project is opened, and is not committed. Objects are merged key by key, `null` removes a key, and lists such as `outputs` are replaced as a whole.

For autocomplete and error checking in your editor, add this to `iridian.json`:

```json
"$schema": "https://raw.githubusercontent.com/esaiaswestberg/iridian/main/packages/sdk/iridian.schema.json"
```

## Entry and modules

Iridian evaluates `entry`, and everything it imports, as one module graph. Declarations (`fixture()`, `group()`, `surface()`, `cueStack()`, ...) register with the show as they execute. Declaring two things with the same `id` is an error.

Imports can use:

- relative paths (`./rig`),
- `@iridian-dmx/sdk` and `@iridian-dmx/fixtures-generic` (provided by the app; `package.json` is only for typings),
- fixture packages installed into `node_modules` (`@iridian-dmx/fixtures-*` or any package following the [package format](fixture-libraries.md#iridian-fixture-packages)),
- definitions in `fixtures/` via `@fixtures/...`.

Iridian's npm packages are `@iridian-dmx/sdk` (with `@iridian-dmx/sdk/stage`), `@iridian-dmx/fixtures-generic` and `@iridian-dmx/create`. Projects written for earlier versions, which import `@iridian/sdk` and the like, keep working unchanged.

Arbitrary npm packages are allowed if they are pure JavaScript with no Node built-ins. The runtime does not provide `fs`, `net` or other Node APIs. See [Scripting runtime](../architecture/scripting-runtime.md).

## State persistence

The values of controls outlast the code and the app. When you save, all controls that are still there keep their values. They are also written to `.iridian/state.json` shortly after they change, and restored when you open the project.

- Controls that nobody has moved have the `default` of the code, also if you change it.
- If the `range` of a control changes, its value is moved into it. If the value makes no sense any more, such as an option that is gone, the control starts from its default.
- The values of controls that you remove are kept in case you bring them back. A control is known by its surface's name and its `id`, which is its label unless you give it another.
- Flash buttons are not on after a restart.

Use `persist: false` to have a control start from its default whenever you save or open the project. With `persistState: false` in `iridian.json`, all controls start from their defaults when you open the project, but not when you save.
