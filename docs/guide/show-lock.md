# Show Lock

Iridian has two modes.

## Programming mode (default)

- Saving a file hot-reloads the changed modules immediately.
- Runtime state is preserved across reloads where identities match: control values, including buttons that are held, and later running effects, cue stack positions, and the transport. Identity is the declared `id`/name: a control is the same one if its surface has the same name and it has the same `id`, or label if it has none. Where it is in the code or on the surface does not matter.
- If the new code fails to type-check, Iridian warns but still loads it. If the code throws at load time, the **last good version keeps running** and the error is shown.

## Show Lock

Turn it on from the toolbar or with a shortcut. A coloured banner indicates the locked state.

- File changes are **detected but not applied**. A "Changes pending" indicator shows a diff of what changed.
- **Apply** runs a full type-check and test-load in an isolated runtime. Only if both succeed is the new code swapped in, at the next frame boundary.
- Type errors block Apply.
- The built-in editor is read-only, unless you choose "Edit anyway". That still requires Apply.
- The manual programmer still works, because you need it for emergencies, but it is visually marked as live.
- The panic actions (blackout, release all, output disable) are always available.

## Choosing what persists through a reload

```ts
const fx = effect('Wave', { ..., keepRunningOnReload: true })   // default true
main.fader('Master', { persist: true })                          // default true
```
