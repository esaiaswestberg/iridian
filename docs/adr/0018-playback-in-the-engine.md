# ADR-0018: The engine plays effects and cues

- **Status:** Accepted. Builds on [ADR-0016](0016-per-frame-functions.md)
- **Date:** 2026-12-07

## Context

Effects, cue stacks and the tempo all have state that changes over time: what is running, how far it has faded, and where the beat is. Functions in the code can hang, throw or be slow ([ADR-0016](0016-per-frame-functions.md)), and every save replaces all of the code. Neither may stop a fade halfway or make a chase jump.

## Options considered

1. **In the script,** on top of functions that set attributes. Simple, but everything stops when the code hangs, and all state is lost or has to be handed over whenever it is loaded.
2. **On the session's thread.** It survives the code, but that thread also reads files and waits for others, so fades would stutter.
3. **On the engine's thread,** as part of computing a frame.

## Decision

The **engine's thread owns all playback state**. The script only declares what there is, and what values it has.

- **Commands** such as "start the effect 'Wave'" go through a queue that the engine empties before each frame. Neither side waits. They name what they are about, so that they also make sense if the code has been replaced meanwhile. The app sends the same commands as the code, without going through it.
- **Values** stay where they were. What an effect sets has numbers just like what code sets in a layer, so it can be a constant, a generator, a signal or a function, and all of it is published in the same way.
- **State is kept by name.** When a show is replaced, the engine finds what is in both versions and lets it carry on.
- **Status** is published with every frame. The script reads it at the start of its own. Commands are numbered, and the status says which was the last to be followed, so that the script does not mistake an old status for a reaction to what it has just done.
- What code starts **while it loads** only counts if it is new. Otherwise, every save would start what was stopped during the show.

## Consequences

- Effects, fades and the beat are exact to the frame, and carry on whatever the code does.
- The app can start and stop everything, and release it, even if the code hangs.
- A command takes effect one or two frames after it was given.
- The script sees the state of effects as of the last frame. It knows of its own commands right away.
- A name that changes is something else. It starts from scratch.
