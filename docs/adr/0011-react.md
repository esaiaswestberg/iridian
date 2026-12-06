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
- Updating hundreds of controls at 44 Hz was a concern. The findings below show that it is not a problem.

## Findings from the M0 spike

Measured for [#8](https://github.com/esaiaswestberg/iridian/issues/8) on 2026-12-06 in a Tauri window (WKWebView) on an M5 MacBook Air, on battery, with React 19.3 and SolidJS 1.9. SolidJS 2.0 was not tested because the stable Vite plugin does not support it yet. The benchmark is in [`spikes/webview`](../../spikes/webview/).

**Conclusion: confirmed.** With 300 faders, the choice of framework makes no visible difference.

All 300 values changed on every update. Times are the mean of two runs:

| Approach | Script only | Script and layout | Frames over 25 ms, at 44 Hz |
|---|---|---|---|
| React, all values in one state | 0.21 ms | 1.55 ms | 0 |
| React, one store subscription per fader | 0.25 ms | 1.60 ms | 0 |
| React, values written directly to the DOM | 0.09 ms | 1.43 ms | 0 |
| SolidJS signals | 0.13 ms | 1.48 ms | 0 |

- **Every approach held 60 fps.** Layout costs far more than either framework, so keeping a control's markup cheap to lay out matters more than how its value gets there.
- **Start with ordinary React state.** Writing to the DOM directly is there if a surface ever needs it.
- **Monaco and three.js** mounted, worked and unmounted cleanly in both frameworks, including Monaco's TypeScript worker under the app's content security policy. React's wrappers are far more widely used: `@react-three/fiber` has about 9.4 million downloads a week, against 3,200 for `solid-three`.
- **SolidJS is smaller:** 5 KB compressed against React's 68 KB. That does not matter for an app that ships Monaco and V8.
- **Hidden windows are throttled.** With the window covered, the same updates took up to four times as long and no frames were drawn. The engine must not depend on the UI keeping pace.
