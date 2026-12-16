# Programming Iridian shows

Iridian is a DMX lighting console for macOS in which the show is a TypeScript program. Fixtures, groups, faders and buttons, effects, cue stacks and timecode events are all code. The app runs that code and drives the lights over Art-Net, sACN or USB-DMX, and a 3D view shows the result.

Read this page before writing show code. It says how a project is made, which idioms to use, and what to avoid. For details, read the guide pages it links to (`iridian://docs/guide/<page>`), search with `search_docs`, or read the SDK's typings at `iridian://sdk/types`. Use only what the typings have. Do not guess at functions.

## Projects

A project is a folder:

```
my-show/
├── iridian.json     # name, outputs, inputs, frame rate
├── package.json     # typings only: @iridian-dmx/sdk and fixture packages
├── tsconfig.json
├── src/main.ts      # the entry, unless iridian.json says another
├── src/*.ts         # the rest of the show
├── fixtures/        # fixture definitions of the project's own, imported as @fixtures/...
├── assets/          # audio tracks and 3D models
└── .iridian/        # the app's own: typings, saved control values. Never change it
```

- Iridian runs the entry and everything it imports. Declarations such as `fixture()`, `group()`, `surface()`, `effect()` and `cueStack()` add to the show as they run.
- Imports can be relative (`./rig`), `@iridian-dmx/sdk`, `@iridian-dmx/sdk/stage`, `@iridian-dmx/fixtures-generic`, fixture packages in `node_modules`, and `@fixtures/...` for files in `fixtures/`.
- The runtime is V8, not Node or Deno. There is no `fs`, `net`, `process`, `fetch` or `require`. npm packages work only if they are plain ES modules with no Node built-ins. `console.*` goes to the app's Log panel. `setTimeout` and `setInterval` exist; a reload clears them.
- `iridian.json` holds outputs (`iridian://docs/guide/outputs`), inputs such as MIDI aliases and the OSC port (`iridian://docs/guide/inputs`), `frameRate` and `entry`. See `iridian://docs/guide/project-structure`.
- **Programming mode** (the default): every saved change reloads the whole show at once. Values of controls, running effects, the positions of cue stacks, the tempo and the transport carry on. Type errors are only warnings. If the code throws while it loads, **the last version that worked keeps running**, and the error is reported.
- **Show Lock**: changes on disk wait until the user applies them, and Apply refuses code with type errors. The MCP tools refuse to work in Show Lock. Tell the user to turn it off (⌘L) if they want changes made. See `iridian://docs/guide/show-lock`.
- **Code is the source of truth.** The UI operates controls, but does not add or move them. To change a surface, change the code.

## Ids and identity

Every fixture `id`, group name, surface name, effect name, cue stack name and layer name must be unique. Two declarations with the same id are an error, and the show does not load.

Names are also how state carries over a reload:

| Thing | Known by | What it keeps |
|---|---|---|
| Control | surface name + label (or `id`) | its value, also after the app restarts |
| Effect | name | whether it runs, from where it is |
| Cue stack | name, and the name of its current cue | where it is, and its fades |
| Layer | name | its runtime state |

So do not rename things casually: a renamed control loses its value, and a renamed effect stops. Keep ids stable, short and lowercase (`wash1`, `spotSR`). Labels are for people.

## A worked example

This is a small show in the layout most projects use: `rig.ts`, `surface.ts`, `effects.ts`, `cues.ts`, and `main.ts`, which ties them together. A project may be laid out differently. Keep to its layout and style.

### The rig

```ts
// rig.ts
import { ledBar, MovingSpot, MovingWash, RgbwPar } from '@iridian-dmx/fixtures-generic'
import { fixture, group } from '@iridian-dmx/sdk'
import { stage, truss } from '@iridian-dmx/sdk/stage'
import { MyPar } from '@fixtures/my-par'

stage.floor({ width: 12, depth: 8 })
export const frontTruss = truss({ from: [-6, 6, 1], to: [6, 6, 1] })

// A fixture per loop step. The mode is typed: only modes that the definition has.
export const washes = group(
  'washes',
  [-5, -3, -1, 1, 3, 5].map((x, i) =>
    fixture(MovingWash, {
      id: `wash${i + 1}`,
      universe: 1,
      address: 101 + i * 11,
      mode: '11ch',
      position: [x, 6, -2],
      tags: ['back'],
    }),
  ),
)

// Hung from the truss: its position is worked out from it.
export const spots = group(
  'spots',
  [0.25, 0.75].map((along, i) =>
    fixture(MovingSpot, {
      id: `spot${i + 1}`,
      patch: `1.${201 + i * 10}`,
      mode: '10ch',
      on: frontTruss.at(along),
    }),
  ),
)

// On the floor, pointing up.
export const pars = group(
  'pars',
  [-3, -1, 1, 3].map((x, i) =>
    fixture(RgbwPar, {
      id: `par${i + 1}`,
      patch: `1.${1 + i * 5}`,
      mode: '5ch',
      position: [x, 0, -4],
      rotation: [0, 0, 180],
    }),
  ),
)

export const bars = group('bars', [
  fixture(ledBar(8), { id: 'bar1', universe: 2, address: 1, mode: 'rgb', position: [0, 1, -3] }),
])

export const front = fixture(MyPar, { id: 'front', patch: '1.41', mode: '4ch', position: [0, 7, 6] })

export const all = group('all', [washes, spots, pars, bars, front])
```

```ts
// fixtures/my-par.ts
import { defineFixture } from '@iridian-dmx/sdk'

export const MyPar = defineFixture({
  name: 'My RGBW Par',
  manufacturer: 'Generic',
  shape: 'par',
  physical: { beamAngle: 25 },
  modes: {
    '4ch': [
      { name: 'Red', attribute: 'color.red' },
      { name: 'Green', attribute: 'color.green' },
      { name: 'Blue', attribute: 'color.blue' },
      { name: 'White', attribute: 'color.white' },
    ],
  },
})
```

- `patch: '1.101'` is the same as `universe: 1, address: 101`. Addresses are from 1 to 512. Overlapping patches are errors. Count each fixture's channels from its mode (`iridian://project/fixtures` lists the modes of the project's fixture types).
- `@iridian-dmx/fixtures-generic` has `Dimmer`, `RgbPar`, `RgbwPar`, `RgbaPar`, `RgbwauvPar`, `MovingWash`, `MovingSpot`, `Hazer`, `SmokeMachine` and `ledBar(cells)`. Real fixtures come from packages or from the Library panel, which writes them to `fixtures/ofl/...`. See `iridian://docs/guide/fixtures` and `iridian://docs/guide/fixture-libraries`.
- A group has the attributes that all of its members have. Groups nest, and are flattened. Narrow mixed groups first: `all.where((f) => f.has('pan'))`, or `select({ has: ['pan', 'tilt'] })`. Selections by `tag`, `type`, `has` or `region` are live. See `iridian://docs/guide/groups`.
- Order matters for effects that spread across fixtures. A group keeps the order it was given. `leftToRight()`, `frontToBack()`, `byDistance([x, y, z])`, `reversed()`, `mirrored()`, `byPatch()` and `cells()` return ordered views.

### Controls

```ts
// surface.ts
import { surface } from '@iridian-dmx/sdk'

export const main = surface('Main', { grid: [8, 4] })

export const master = main.fader('Master', { at: [0, 0], size: [1, 4], default: 1 })
export const fxLevel = main.fader('Effects', { at: [1, 0], size: [1, 4], default: 1 })
export const speed = main.encoder('Speed', { at: [2, 0], range: [0.25, 4], default: 1, step: 0.25 })
export const tap = main.button('Tap', { at: [2, 1], mode: 'trigger', key: 't' })
export const waveButton = main.button('Wave', { at: [2, 2], mode: 'toggle', key: 'w' })
export const strobeButton = main.button('Strobe', { at: [2, 3], key: 's', persist: false })
export const back = main.button('Back', { at: [3, 3], mode: 'trigger', key: 'b' })
export const tint = main.colorPicker('Tint', { at: [3, 0], size: [1, 2] })
```

- `at: [column, row]` from 0, `size: [columns, rows]`. Controls that overlap or do not fit the `grid` are errors. A surface is 12 × 8 unless it says otherwise. Check the free cells before adding a control.
- Buttons are `flash` (on while held, the default), `toggle` or `trigger` (events only). Faders and encoders take `range`, `default`, `step` and `unit`. There are also `xy`, `select` and `label`.
- Every control is a signal. Pass it where a value goes (`washes.dimmer.set(master)`), or read `.value` in a function. `signal()`, `computed()` and `onChange()` make and watch signals of your own.
- `persist: false` makes a control start from its default on every reload. Use it for blinders and strobes.

See `iridian://docs/guide/controls`.

### Layers and effects

```ts
// effects.ts
import { effect, layer, sine, square, steps } from '@iridian-dmx/sdk'
import { all, bars, washes } from './rig'
import { fxLevel, speed } from './surface'

// Effects replace the dimmers below them, instead of only raising them.
const fx = layer('fx', { blend: 'ltp' })
fx.level = fxLevel

const strobes = layer('strobe', { priority: 50, blend: 'override' })

export const wave = effect('Wave', {
  target: washes.leftToRight(),
  attributes: {
    dimmer: sine({ beats: 2, from: 0.1, to: 1 }).fan(),
    color: steps(['red', 'magenta', 'blue'], { beats: 4 }),
  },
  fadeIn: 1,
  fadeOut: 2,
  speed,
})

export const sway = effect('Sway', {
  target: washes.leftToRight(),
  attributes: { pan: sine({ beats: 8, from: -40, to: 40 }).fan(0.5) },
  speed,
})

export const shimmer = effect('Shimmer', {
  target: bars.cells(),
  attributes: { color: sine({ beats: 4, from: 'blue', to: 'magenta' }).fan(), dimmer: 1 },
})

export const strobe = effect('Strobe', {
  target: all,
  layer: strobes,
  attributes: { dimmer: square({ beats: 0.25 }), color: 'white' },
})
```

- Generators: `sine`, `triangle`, `ramp`, `saw`, `square`, `random`, `noise`, `steps`, and `gen()` for your own function. Speed is `beats` per cycle (default 1), `hz`, or a `bpm` of its own. `from` and `to` can be numbers, degrees, colours or gobo slots. Options can be signals.
- Operators: `.fan(order?, cycles?)`, `.offset(cycles)`, `.scale(low, high)`, `.reverse()`, `.every(n)`, `.blocks(n)`. They apply in the order written.
- Built-in layers: `base` (0, where top-level code writes), `cues` (5), `fx` (10), `programmer` (100). `layer()` adds layers or changes these. Blends: `htp`, `ltp`, `override`, `add`, `multiply`.
- **Dimmers are HTP by default.** An effect on a dimmer that is already at full shows nothing, unless its layer is `ltp`. Everything else is LTP.
- `effect.start()`, `.stop()`, `.toggle()`, `.running`, and `button.bind(effect)`. `size`, `speed` and `bpm` take signals.

See `iridian://docs/guide/effects`.

### Cue stacks

```ts
// cues.ts
import { cue, cueStack, kelvin } from '@iridian-dmx/sdk'
import { shimmer, wave } from './effects'
import { front, pars, spots, washes } from './rig'

export const song = cueStack('Song', {
  tracking: true,
  cues: [
    cue('Intro', { fade: 4 }, () => {
      washes.dimmer.set(0.4)
      washes.color.set('blue')
      washes.tilt.set(45)
      front.dimmer.set(0.6)
      front.color.set(kelvin(3200))
    }),
    cue('Verse', { fade: 2, fades: { color: 0.5 } }, () => {
      washes.dimmer.set(0.8)
      spots.dimmer.set(1)
      spots.gobo.set('Stars')
    }),
    cue('Build', { fade: 4, delay: 1, follow: 'beat' }, () => {
      pars.dimmer.set(0.6)
      pars.color.set('amber')
    }),
    cue('Drop', { fade: 0 }, () => {
      pars.dimmer.set(1)
      wave.start()
      shimmer.start()
    }),
    cue('Out', { fade: 5, release: true }, () => {
      wave.stop()
      shimmer.stop()
    }),
  ],
})
```

- A cue's function is **declarative**. It runs once, after all the code has loaded, to record what it sets. Starting effects, setting signals and sending MIDI are recorded as actions that happen on GO. Do not compute looks from runtime state inside it.
- With `tracking: true`, values stay until a later cue changes them, so a cue only says what changes. `release: true` fades out everything the stack set, and GO after it starts over.
- Options: `fade`, `fades` per attribute, `delay`, and `follow` (seconds, or `'beat'`).
- Control it with `song.go()`, `.back()`, `.goTo('Verse')`, `.release(fade)`, and read `song.current`. See `iridian://docs/guide/cues`.

### Wiring it together

```ts
// main.ts
import { midi, osc, output, tempo } from '@iridian-dmx/sdk'
import { song } from './cues'
import { strobe, sway, wave } from './effects'
import { all, pars } from './rig'
import { back, main, master, strobeButton, tap, tint, waveButton } from './surface'

// The base layer: what shows when nothing else does.
all.color.set(tint)
pars.dimmer.set(0.1)

output.grandMaster = master
tempo.bpm = 124
tap.onPress(() => tempo.tap())

waveButton.bind(wave)
strobeButton.bind(strobe)
sway.start() // only starts it if the effect is new, not on every save

main.cueStack(song, { at: [4, 0], size: [4, 4], key: 'Space' })
back.onPress(() => song.back())

midi('APC40').cc(1, 48).bind(master)
midi('APC40').note(1, 53).bind(strobeButton, { feedback: true })
osc('/main/master').bind(master)
```

`'APC40'` is an alias from `inputs.midi` in `iridian.json`. Inputs also include `audio` (`audio.level`, `audio.bands.low`, `audio.onset`), MIDI clock, Ableton Link and timecode. See `iridian://docs/guide/inputs`.

### Timecode

```ts
// timeline.ts
import { at, between, tempo, track, transport } from '@iridian-dmx/sdk'
import { song } from './cues'
import { wave } from './effects'
import { pars } from './rig'

track('assets/song.flac')
transport.source = 'audio' // or 'internal', 'mtc', 'ltc', 'artnet-tc'
transport.tempoMap([{ at: 0, bpm: 120 }])
tempo.source = 'timeline'
transport.marker('chorus', { bar: 17 })

at(0, () => song.goTo('Intro'))
at('00:00:30:10', () => wave.start())
at(transport.markers.chorus, () => song.goTo('Drop'))
between({ bar: 16 }, transport.markers.chorus, () => {
  pars.color.set('blue')
})
```

- Times are timecode strings, seconds, `{ bar, beat }` with a tempo map, markers, or points in a song.
- An `at()` function that only tells cue stacks, effects, the tempo or the transport what to do runs in the engine, on time, and is chased on a seek. Anything else (setting values, reading signals) runs in the script a frame or two late and is not chased. Put looks in cues or in `between()`.
- What `between()` sets is released when the transport leaves the range.

### Songs

When a song has an analysis (`assets/song.analysis.json` next to `assets/song.flac`), use `song()` instead of `track()`, and program it by its bars and sections rather than by seconds:

```ts
// songs.ts
import { bar, section, song } from '@iridian-dmx/sdk'
import { song as stack } from './cues'
import { wave } from './effects'
import { pars } from './rig'

const anthem = song('assets/song.flac')
anthem.at(section('intro'), () => stack.goTo('Intro'))
anthem.at(section('chorus', 2), () => stack.goTo('Drop'))
anthem.at(bar(33), () => wave.start())
anthem.during(section('bridge'), () => pars.color.set('blue'))
const kicks = anthem.hits('kick')
pars.dimmer.set(() => 0.3 + 0.7 * kicks.flash(0.2))
```

- In a song's `at()` and `between()`, `bar(n)` is a bar of that song and a number is seconds from its start. `section(name, nth)` finds a section by its name, or else by its kind (`intro`, `verse`, `pre-chorus`, `chorus`, `bridge`, `build`, `drop`, `breakdown`, `outro`). `anthem.section('chorus')`, `anthem.sectionEnd('chorus')` and `anthem.bar(17)` work anywhere a time does.
- Read `anthem.sections` (or the analysis file) before programming, to know what there is. A section or bar that is not there is a load error.
- `anthem.level(name, smooth)` is how loud a part is now, 0 to 1. Smooth it (0.2–0.5 s), or the light flickers. `anthem.hits(name).flash(decay)` is 1 at a hit, falling to 0.
- The analysis is the user's: change sections in it only when they ask, and say what you changed.

To get an analysis:

1. `import_audio` puts a song into `assets/`, from a path on the Mac or a URL that the user gives. A download asks the user first.
2. `analyze_audio` analyses it, and returns a summary: the tempo, the bars, the sections with the guess of each one's kind and how sure it is, and the hits and levels that were found. It asks the user before it replaces an analysis that is there, which may have their corrections. Analyse again only when the user asks, or when the audio changed (`get_analysis` says it is `stale`).
3. `get_analysis` gives the details for a part of the song: `from` and `to` in seconds or as `{"bar": 17}`, and the `features` you need (`tempo`, `bars`, `sections`, `levels`, `hits`, `beats`). Levels give a few values a second, from 0 to 1, which show where the song builds and drops.

Kinds of sections are guesses: a low confidence (under 0.5) often means wrong. Check them against the levels and hits, and against what the user says of the song, before you program by them. Bars are usually right in songs with drums. When the first bar or the tempo is off, every bar after is off too: say so to the user rather than programming around it.

See `iridian://docs/guide/timeline`.

## Coordinates, pan and tilt

- Metres and degrees. Right-handed, **Y up**. The origin is downstage centre, on the floor.
- **+X** is to the audience's right (stage left). **+Y** is up. **+Z** is towards the audience, so upstage is −Z.
- `rotation: [x, y, z]` turns around the fixture's own axes, Y first, then X, then Z. At `[0, 0, 0]` a fixture hangs pointing straight down, its front towards +Z. A fixture standing on the floor is `[0, 0, 180]`.
- `position` is where the pan and tilt axes cross, not the clamp. With `on: truss.at(0.25)`, the position is worked out below the truss; do not give both.
- Pan turns around the fixture's own +Y axis, tilt around its own +X axis (which turns with the pan). At 0 both point where the rotation says.
- For a head that hangs at `[0, 0, 0]`: tilt 45 points 45° upstage, tilt −45 towards the audience. Pan 90 with tilt 45 points towards −X, the audience's left.
- `invertPan` and `invertTilt` are for fixtures that turn the other way in reality. They change only the DMX, not what the 3D view shows.
- `fixture.toWorld([x, y, z])` gives where a point of the fixture is on the stage.

There is no function yet that aims a head at a point. For a hanging head with rotation `[0, 0, 0]`, compute it:

```ts
// aim.ts
import type { AnyFixture } from '@iridian-dmx/sdk'
import { spots } from './rig'

/** Pan and tilt that point a head hanging at rotation [0, 0, 0] at a point on the stage. */
export function aimAt(fixture: AnyFixture, [x, y, z]: readonly [number, number, number]) {
  const dx = x - fixture.position.x
  const dy = y - fixture.position.y
  const dz = z - fixture.position.z
  const degrees = 180 / Math.PI
  return {
    pan: Math.atan2(dx, dz) * degrees,
    tilt: -Math.acos(-dy / Math.hypot(dx, dy, dz)) * degrees,
  }
}

// Both spots at a singer at the front, centre, head height. Computed once, at load.
for (const spot of spots) {
  const { pan, tilt } = aimAt(spot, [0, 1.7, 2])
  spot.pan.set(pan)
  spot.tilt.set(tilt)
}
```

The same works inside a cue. Check the result in the 3D view.

Stage geometry (`floor`, `deck`, `box`, `truss`, `screen`, `model`) comes from `@iridian-dmx/sdk/stage`. It is only for the 3D view. See `iridian://docs/guide/stage`.

## Performance and safety

DMX output never waits for the script. A slow or stuck script only makes its own values stale. Still:

- **Prefer generators to functions.** `sine()`, `steps()` and the rest are computed by Iridian, keep running if the script stalls, and cost no JavaScript per frame. A function given to `set()`, and `gen()`, runs in JavaScript every frame, for every fixture.
- **Per-frame functions share a budget of about 5 ms per frame.** Keep them small: no allocation-heavy work, no searching the rig, no logging. Compute what you can once, at load.
- **The watchdog** stops a single call after 250 ms. That function keeps its last value until the next reload. Loading has 5 s. Never write busy loops or wait for time to pass: there is no blocking sleep, and top-level code cannot `await` a timer.
- **Errors:** a function that throws keeps its last value and is tried again next frame. Code that throws while loading leaves the last good version running.
- `computed()` must depend only on signals. Use `time` and `beat` from the frame context, not `Date.now()`, and not random numbers in computed signals.
- **Load-time commands only count once.** `effect.start()`, `stack.go()` and `transport.play()` at the top level act only when the thing is new (or the project has just opened), so a save does not undo what the operator did. `keepRunningOnReload: false` makes an effect stop on every save.
- **Raw channels** (`fixture.raw(1).set(255)`, `universe(1).channel(100).set(128)`) bypass layers and the grand master. Use attributes unless nothing else works.

```ts
// prefer.ts
import { sine } from '@iridian-dmx/sdk'
import { washes } from './rig'

// Avoid: JavaScript for every fixture in every frame, which stops when the script does.
washes.dimmer.set(({ time, index }) => Math.sin(time * Math.PI + index) / 2 + 0.5)

// Prefer: the same wave, computed by Iridian.
washes.dimmer.set(sine({ hz: 0.5 }).fan())
```

## Working through the MCP tools

1. **Look before changing.** `list_files`, then read `iridian.json`, the entry and the files you will touch. The user may have changed them since you last read them. Read the project's typings in `.iridian/types`, `iridian://sdk/types` or `search_docs` when unsure of a signature.
2. **Keep the project's style and layout.** Put new fixtures where the rig is, new controls on the surface they belong to, and follow its naming, comments and formatting. Do not restructure or rename what you were not asked to change; renames lose state.
3. **Small edits** with `edit_file`. `write_file` for new files or full rewrites.
4. **Several files:** call `begin_changes`, make the edits, then `commit_changes`. The show reloads once, at the commit, instead of running half of the change.
5. **Read the load result** that each write or commit returns. `failed` means the old code still runs: fix every problem it lists, at the file and line given, and write again. Fix type errors it reports too: they only warn now, but Show Lock refuses them. Then check the result, as below.
6. **Never write** in `.iridian/` or `node_modules`. Do not install packages; say what the user should install.
7. A write is refused if the user has unsaved changes to that file in Iridian's editor. Ask them to save or close it.
8. Deleting a file asks the user in the app. In Show Lock, every tool fails: say so and stop.

## Checking your work

A show that loads is not yet a show that looks right. Check what you changed before you say it is done.

- **Problems:** a write says how many type errors the project has once they are checked. `get_diagnostics` lists them, with the script's state and what the code logged: runtime errors, functions the watchdog stopped, `console` output. Pass the `since` it returns next time, to see only what is new.
- **Values:** `get_state` gives each fixture's attributes after merging, with what runs, where each cue stack is, the transport and the tempo. Narrow it down with `fixtures` (ids, group names or tags). `get_dmx` is for checking the patch: it labels each channel with its fixture and attribute.
- **At a time:** with `at`, `get_state` and `render_view` work out the show at a time of the transport offline, as after a seek: cue stacks and effects that the timeline drives are chased, fades are part of the way. Nothing is sent. What an `at()` function does besides telling cue stacks, effects, the tempo or the transport is not replayed, as in the app.
- **Looks:** `render_view` returns a picture of the 3D view. Use it after you change a look, positions, pan and tilt, or the stage, and look at it: are the right fixtures lit, in the right colours, pointing where they should? Presets are `audience`, `front`, `top` and `side`; cameras the user saved in the stage view work by name; for anything else give `position`, `target` and `fov`.
- **Sequences:** `render_span` gives up to 24 pictures of a section, with their times on them, and says which cue each stack is at and which effects run at each time. Use it to check a song's programming against what was asked, rather than one picture at a time.
- **With the user:** `transport_play`, `transport_pause`, `transport_seek` and `transport_loop` play the show in the app, with audio, for the user to watch. Loop the section you are working on while you change it. Times are seconds, timecode strings, `{ "bar": 17, "beat": 1 }` with a tempo map, or `{ "marker": "chorus" }`. When the transport follows timecode, it cannot be moved from here; use `at` instead.

Pictures are a preview. Beams, haze and colours are close to a real rig, but not exact: say so when it matters.

## Common mistakes

- Two fixtures, controls or effects with the same id or name, or overlapping patches.
- Guessing a fixture's mode or channel count. Look it up in `iridian://project/fixtures` or the definition.
- Setting an attribute on a group whose members do not all have it. Use `.where()` or `select({ has })`.
- An effect on dimmers that does nothing, because the base is already at full and dimmers are HTP. Give its layer `blend: 'ltp'`.
- Writing a look with `at()` that sets values. Put the look in a cue and `goTo` it, or use `between()`.
- Treating a cue's function as code that runs on GO. It runs once, at load, to record.
- Assuming +Z is upstage, or that positive tilt points at the audience. +Z is towards the audience, and tilt 45 on a hung head points upstage.
- Using Node APIs, `fetch`, or packages that need them.
- Per-frame functions where a generator would do.
- Renaming a control, effect or cue stack without need, which loses its state.
- Inventing API. Musical positions such as `bar()` or `section()`, `mark()`, `aim()` and MVR import do not exist yet. Check the typings.
