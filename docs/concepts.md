# Concepts & glossary

This page defines the terms used across Iridian's docs, API and UI. Terms are grouped by topic, and each has a short definition. Follow the links for more detail.

## Show & project

**Project**
: A folder containing an `iridian.json` manifest and TypeScript source files. A project describes one show. See [Project structure](guide/project-structure.md).

**Show**
: The running instance of a project: the loaded code, its fixtures and controls, and their current state.

**Programming mode**
: The default mode. Code changes are hot-reloaded as soon as files are saved.

**Show Lock**
: Performance mode. Code changes are staged and only applied when you explicitly confirm. See [Show Lock](guide/show-lock.md).

**State file**
: `.iridian/state.json` in the project. It holds persisted control values (fader positions, toggles) between launches and is gitignored by default.

## DMX & output

**DMX512 (DMX)**
: The standard protocol for lighting control. It sends 512 **channels** (slots), each 0–255, roughly 44 times per second.

**Universe**
: One set of 512 channels. Iridian supports an unlimited number of universes, numbered from 1.

**Address**
: The first channel (1–512) a fixture listens on within a universe.

**Patch**
: Assigning a fixture to a universe and address.

**Output / Interface**
: A destination for universes: an Art-Net node, an sACN stream, or a USB-DMX device. One universe can be sent to several outputs.

**RDM**
: Remote Device Management. Two-way communication over DMX, used to discover fixtures and set their address remotely.

## Fixtures

**Fixture**
: One controllable device: a moving head, par, LED bar, strobe, hazer, smoke machine or plain dimmer.

**Fixture definition**
: Describes a fixture *type*: its modes, channels, attributes and physical properties. It comes from a [fixture library](guide/fixture-libraries.md).

**Mode**
: One of a fixture type's channel layouts (e.g. "8ch", "Extended"). It is chosen when patching.

**Attribute**
: An abstract, device-independent parameter: `dimmer`, `color`, `pan`, `tilt`, `zoom`, `focus`, `gobo`, `strobe`, `fog`, and so on. Code sets attributes, and Iridian maps them to channels.

**Raw channel**
: A direct channel value, for cases no attribute covers.

**Head / cell**
: A sub-unit of a multi-cell fixture (e.g. each pixel of an LED bar). Heads are fixtures in their own right for selection and effects.

## Selection

**Group**
: A named, ordered collection of fixtures.

**Selection / query**
: A dynamic set of fixtures matched by type, tag, attribute support or position.

**Ordering**
: How a group's fixtures are sorted for effects, e.g. left-to-right, by distance from a point, or in patch order.

## Controls

**Surface**
: A named page of controls laid out on a grid, declared in code.

**Control**
: A fader, button, encoder, XY pad, colour picker or label on a surface.

**Reactive value (signal)**
: A value that other code can read and subscribe to. Control values, MIDI inputs, the tempo and the timecode position are all signals.

**Binding**
: A connection from an external input (MIDI CC, OSC address) to a control, optionally with feedback back to the device.

## Playback

**Layer**
: A source of attribute values with a **priority** and a **blend mode**. Effects, cue stacks, controls and the programmer each write into layers.

**Blend mode**
: How a layer combines with the layers below it: `htp`, `ltp`, `add`, `multiply` or `override`.

**HTP / LTP**
: Highest Takes Precedence and Latest Takes Precedence, the classic console merge rules.

**Programmer**
: The manual-control layer used from the UI for focusing and testing. It has the highest priority by default.

**Generator**
: A function of time, beat and fixture index that returns attribute values (e.g. `sine`, `square`, `ramp`, `random`).

**Operator**
: A transformation applied to a generator or effect, e.g. `fan`, `offset`, `chase`, `reverse` or `scale`.

**Effect**
: A generator plus its operators, applied to a selection, running on a layer, with a lifecycle (start, stop, fade).

**Cue**
: A stored state of attribute values with fade times.

**Cue stack (cue list)**
: An ordered list of cues with GO/BACK, crossfades and tracking.

**Tracking**
: In a cue stack, values that a cue does not change carry over from earlier cues.

## Time

**Transport**
: The show's time position and play state.

**Clock source**
: Where the transport gets its time from: internal, an audio file, MTC, LTC or Art-Net Timecode.

**Tempo / BPM**
: The beat clock used by effects. Its source is manual, a control, tap, MIDI clock, Ableton Link or audio analysis.

**Timeline**
: Events scheduled against the transport with `at()`. The timeline view shows them, together with audio waveforms.

## Visualizer

**Stage**
: The 3D scene: fixtures, stage geometry (truss, decks) declared in code, and optional imported venue models.

**Coordinates**
: Metres, Y-up, with the origin at downstage centre. +X is stage left as seen from the audience (i.e. to the audience's right), +Y is up, and +Z is toward the audience. Rotations are in degrees. See [Stage](guide/stage.md).
