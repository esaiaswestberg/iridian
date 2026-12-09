# Show Lock

Iridian has two modes.

## Programming mode (default)

- Saving a file hot-reloads the changed modules immediately.
- Runtime state is preserved across reloads where identities match: control values, including buttons that are held, the tempo, the transport, running effects and the positions of cue stacks. Identity is the declared `id`/name: a control is the same one if its surface has the same name and it has the same `id`, or label if it has none. Where it is in the code or on the surface does not matter.
- If the new code fails to type-check, Iridian warns but still loads it. If the code throws at load time, the **last good version keeps running** and the error is shown.

## Show Lock

Turn it on with **Show Lock** in the toolbar, or ⌘L. An orange banner indicates the locked state.

- File changes are **detected but not applied**, and neither are changes to `iridian.json`. The banner says how many files have changed, and **Show changes** lists them and compares them with what is running.
- **Apply** runs a full type-check and test-load in an isolated runtime. Only if both succeed is the new code swapped in, at the next frame boundary. State is preserved as with any reload. If anything is wrong, the banner says what, and what was running carries on as if nothing had happened.
- Type errors block Apply, wherever in the project they are. So do files that change while they are being checked.
- The built-in editor is read-only, unless you choose **Edit anyway**. That still requires Apply.
- If the code that is running has to be [started again](../adr/0017-restarting-scripts.md), it is the version that was running, not the one on disk.
- The manual programmer still works, because you need it for emergencies, but it is visually marked as live.
- The panic actions (blackout, release all, output disable) are always available.

Turning Show Lock off loads all changes at once, as in Programming mode, so Iridian asks first if there are any. It is off whenever a project is opened, except after a [crash](#after-a-crash).

## After a crash

If Iridian quits unexpectedly, start it again. It opens the project that was open and carries on from where it was, to the second: the values of controls, the effects that were running, the cues that stacks were at, what was set by hand, the tempo, the transport, blackout and whether output is enabled. Fades and the cues' actions are not repeated.

If Show Lock was on, it still is, and **what was running runs again**, not what is on disk. Changes that were not applied still wait.

If the transport was playing audio, it is paused where it was, so that no sound starts by itself.

If a show that was restored crashes again within half a minute, Iridian starts without it, and asks whether to restore it.

A banner says what happened. **Show report** shows the crash report, which stays on your computer. **Report on GitHub** opens a page in your browser where you can tell us about it and attach the report, if you want to.

## Choosing what persists through a reload

<!--
```ts
import { surface } from '@iridian-dmx/sdk'

const main = surface('Main')
```
-->

```ts
main.fader('Master', { at: [0, 0] })                              // keeps its value
main.button('Blinder', { at: [1, 0], mode: 'toggle', persist: false })   // is off again
```

Effects go on as well, unless they have `keepRunningOnReload: false`.
