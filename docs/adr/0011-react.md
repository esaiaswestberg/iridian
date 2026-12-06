# ADR-0011: Frontend framework: React

- **Status:** Accepted
- **Date:** 2026-12-06

## Context

The app shell ([#3](https://github.com/esaiaswestberg/iridian/issues/3)) needs a UI framework before the framework spike ([#8](https://github.com/esaiaswestberg/iridian/issues/8)) has run. Surfaces can have hundreds of controls updating at 44 Hz, and the UI also hosts dockable panels, Monaco and three.js.

## Options considered

1. **React:** the largest ecosystem, including docking, Monaco and three.js integrations. Re-rendering components at 44 Hz is costly unless high-rate values bypass it.
2. **SolidJS:** fine-grained reactivity suits high-rate updates. Fewer ready-made libraries.
3. **No framework until the spike:** keeps the choice open, but the shell would need rework.

## Decision

Use **React**. Panels are docked with **dockview**, whose core is framework-independent.

## Consequences

- Ready-made libraries for most of the UI.
- High-rate values must not flow through ordinary React state. Controls will need to update the DOM directly or through narrow subscriptions.
- The 44 Hz update performance has not been measured. The benchmark in #8 can still confirm or supersede this decision.
