# Vision

## One sentence

Iridian is a lighting console in which **the show is a program**. You describe the rig, the controls and the looks in TypeScript, and Iridian runs that program in real time against real DMX hardware.

## Why

Traditional lighting consoles and PC lighting software are built around a fixed set of concepts: cues, palettes, effects engines and executor faders. They are powerful inside those concepts and rigid outside them. If you want a fader to change the BPM of one effect, or a button to start a chase whose direction depends on another fader, or a smoke machine that fires only on every fourth downbeat after the chorus, you usually end up fighting the tool.

Iridian turns this around:

- **Everything is addressable from code:** fixtures, groups, faders, buttons, MIDI notes, timecode, beats and audio levels.
- **Behaviour is code:** a fader is just a value, and you decide what it does.
- **A show is a folder of text files.** It can be diffed, reviewed, versioned with git, copied between shows and shared as packages.

## Who it is for

Iridian has two primary audiences, and the docs serve both equally:

1. **Lighting designers and programmers who are comfortable with code:** club and touring LDs, installation designers, and people who already script their way around their console's limits.
2. **Developers who want to control lights:** creative coders, people building installations, and musicians programming their own shows. The [lighting primer](guide/lighting-primer.md) teaches them DMX.

## Principles

1. **Output never stops.** User code can throw, hang or be mid-reload, and DMX output continues from the last good frame. A script bug must never black out a show.
2. **Code is the source of truth.** Anything in the UI that defines the show (surfaces, fixtures, cues) comes from code. The UI is for *operating* and *visualising* the show, plus a basic manual programmer for focusing and testing.
3. **Abstract by default, raw when needed.** You write `color = 'orange'`, and the fixture library works out the channels. A raw-channel escape hatch is always available.
4. **Fast feedback while programming, safety while performing.** Live reload in Programming mode; explicit apply in [Show Lock](guide/show-lock.md).
5. **Plain files, open formats.** Projects are TypeScript, and fixture libraries are imported from open formats (OFL, GDTF, QLC+).
6. **Typed.** The SDK is fully typed, so a fixture's attributes, modes and ranges show up in autocomplete.

## Non-goals for v1

- Windows and Linux builds (macOS first; the architecture must not prevent them).
- Network-connected tablet or phone remotes.
- An editable, DAW-style timeline. The v1 timeline *visualises* code.
- A full console-style programmer with palettes, presets and record-to-cue.
- Placing controls by drag and drop in the UI. Surfaces are declared in code.
- Video or pixel mapping beyond what fixtures expose as attributes.

These are tracked under the **Future** milestone.

## What v1 means

A lighting designer can take a macOS laptop with a USB-DMX or network node to a real gig and:

- patch a mixed rig from manufacturer fixture libraries,
- see it in 3D,
- build faders, buttons and MIDI mappings in code,
- run effects that follow BPM from MIDI clock, Ableton Link or audio,
- run a timecoded show from an audio track or external timecode,
- lock the show and trust it to run for hours.
