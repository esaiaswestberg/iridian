# ADR-0020: Pan and tilt turn around a fixture's own axes

- **Status:** Accepted. Builds on [ADR-0008](0008-coordinate-system.md)
- **Date:** 2026-12-08

## Context

The visualizer has to show where a moving head points. ADR-0008 says what a fixture's rotation means, but nothing said which way a head turns when its pan or tilt goes up, or around which point.

## Options considered

1. **Around the fixture's own Y and X axes, counterclockwise** as seen from where the axis points to. Rotation already works that way, and GDTF does too, so its models ([#113](https://github.com/esaiaswestberg/iridian/issues/113)) will not need signs flipped.
2. **Tilt towards the front.** That may be more intuitive for a head that faces the audience, but it is the opposite of what the same number means as a rotation.

## Decision

Pan turns around the fixture's **+Y** axis, and tilt around its **+X** axis, which turns along with the pan. Both go through the fixture's position. At 0 a head points where its rotation says.

So if a head is not rotated and hangs, tilt 45 points it 45° upstage from straight down. With pan 90 as well, it points towards −X, the audience's left.

## Consequences

- A fixture that turns the other way in reality needs `invertPan` or `invertTilt`. These only change what is sent, so the visualizer shows what the code says.
- A fixture's position is where its axes cross, not where it is clamped.
