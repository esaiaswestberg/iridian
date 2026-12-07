# ADR-0017: Starting stopped scripts again

- **Status:** Accepted. Refines [ADR-0016](0016-per-frame-functions.md)
- **Date:** 2026-12-07

## Context

[ADR-0016](0016-per-frame-functions.md) lets a script carry on without a function that hangs. That does not work if a function cannot be interrupted, if code that follows a promise hangs, or if memory runs out. The script has then stopped, and everything keeps its value until the code is saved again.

In the middle of a show, nobody is there to save the code. A slow leak that takes two hours to fill the memory would freeze the lights, although the same code would be fine for another two hours.

## Options considered

1. **Stay stopped,** as before.
2. **Start the code on disk.** It may have been edited since, and be broken. In Show Lock, it must not be applied.
3. **Start the code that was running.** This needs its source to be kept.

## Decision

A script that stops by itself is **started again, from the code that was running**. The source of every module is kept in memory for this.

Only if it ran for at least **ten seconds**. If it stops sooner, it would only do so again, and stays stopped until the code changes.

A function that can be interrupted is still just left out, as that keeps everything else.

## Consequences

- A show survives leaks and rare hangs. Controls keep their values, as they do on any reload. Everything else that the code remembers is lost.
- The lights hold still for a moment, usually well under a second.
- Commands that the code gave while it was loading, such as blackout, are not repeated.
