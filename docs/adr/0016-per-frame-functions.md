# ADR-0016: Functions that run every frame

- **Status:** Accepted
- **Date:** 2026-12-07

## Context

`wash.dimmer.set(() => …)` runs the project's code in every frame, and any code can throw, hang or use up memory. None of that may stop or delay DMX output.

## Options considered

1. **Call functions from the engine,** before each frame. Values are never late, but a slow function delays the output.
2. **The engine waits for the script, with a time limit.** Every frame of a slow script would be late by that limit.
3. **The engine never waits.** It uses the latest values there are.

For a function that hangs, the choices are to start a new isolate from the last good code, as first planned, or to carry on in the same isolate without that function. A new isolate runs into the same hang again, and resets everything else the code remembers.

## Decision

**The engine never waits.** After it has sent a frame, it wakes the script's thread with the time of the next one. The script calls its functions and publishes all values at once. The engine picks up whatever was published last.

Functions are also called once at the end of loading, so a show's first frame is complete. If one fails then, loading fails, and the version before carries on.

| A function… | It | Others |
|---|---|---|
| throws, or returns something wrong | keeps its last value, and is tried again in the next frame | carry on |
| takes more than 250 ms | is stopped, and keeps its value until the code changes | carry on |
| cannot be stopped, even after 2 s more | keeps its value until the code changes | the same |
| hangs in code that follows a promise, or uses up all memory | keeps its value until the code changes | the same |

All of these are logged, with the place in the code. An error that repeats in every frame is logged once.

Saving always starts over on a new thread, even if the old one is stuck.

## Consequences

- Output does not depend on the script in any way. Tests check the packets while functions misbehave in each of these ways.
- A slow script makes its own values change less often, and nothing else.
- Values are computed for the time of the frame that they are for. If the script misses a frame, they are from the one before.
- V8 can interrupt JavaScript, but not all native code. A stuck thread stays until its call returns, and uses a processor core meanwhile.
- A budget for all functions together, with warnings before anything goes wrong, is left to [#66](https://github.com/esaiaswestberg/iridian/issues/66).
