# Examples

Example show projects, also used as integration tests.

| Example | Shows |
|---|---|
| [first-light](first-light/) | A single dimmer |
| [basic-rig](basic-rig/) | Pars, moving heads and an LED bar, in groups |
| [midi-controller](midi-controller/) | Faders and buttons, on a surface and on a MIDI controller, and OSC |
| [club-show](club-show/) | Layers, effects that follow the tempo, and a cue stack |
| [theatre-cues](theatre-cues/) | A play: a numbered cue list with fades, delays, follow cues, a blackout and house lights |
| [timecoded-show](timecoded-show/) | A song that is the clock, with events, markers and a tempo map on its timeline |
| [concert-stage](concert-stage/) | A stage with trusses, risers and 3D models, for the [visualizer](../docs/guide/stage.md) |

They send DMX to `127.0.0.1`, your own computer. Change `host` in `iridian.json` to send it to your lights.
