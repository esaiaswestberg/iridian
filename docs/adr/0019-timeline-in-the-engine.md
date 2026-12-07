# ADR-0019: The engine plays the timeline

- **Status:** Accepted. Builds on [ADR-0018](0018-playback-in-the-engine.md)
- **Date:** 2026-12-07

## Context

`at()` takes a function, which can do anything. But what it does must happen on time, even if other code is slow, and a seek has to find out how the show would be at another position without the events in between being seen.

## Options considered

1. **Call the functions when their time comes.** Simple, but every event is a frame or two late, nothing happens if the code hangs, and a seek would have to call them all at once, along with everything else that they do.
2. **Only accept descriptions,** such as `at('00:00:12:00', go(song))`. Exact, but a second language for what code can do already.
3. **Find out what each function does when the code loads,** as with cues.

## Decision

**The function is called once when the code loads**, and what it tells Iridian is recorded instead of done.

- If that is all it does, **the engine does it**, at the exact time. That goes for cue stacks, effects, the tempo and the transport.
- If it does anything else (sets values, uses signals, writes to the log, and so on), **the code is called** when it is time.
- What `between()` sets is set by a **hidden effect** that runs exactly as long as the transport is in there. It follows from the position alone, so seeking and reloading need no special treatment.
- On a seek, the engine **plays all earlier events in its head**, including cues that follow others, to find out which cue each stack would be at since when, and which effects would be running. Then it moves only those stacks and effects that the timeline has something to do with.
- **Reloading** is not a seek. Nothing fires or is chased.

## Consequences

- Events are exact, fades in them start at their time and not at that of a frame, and they happen whatever the code does.
- A function that decides something without using signals, such as by `Math.random()`, has only decided once.
- What a function sets by itself is not replayed on a seek. `between()` and cues are for that.
- A seek takes time in proportion to the events before it, on the engine's thread. There is a limit of 20,000 steps.
