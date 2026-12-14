# App & UI

## Shell

**Tauri 2** ([ADR-0002](../adr/0002-tauri.md)). The Rust core runs in-process. The UI is a web frontend in the system WebView (WKWebView on macOS).

## Frontend

- Framework: **React** ([ADR-0011](../adr/0011-react.md)). It handles 300 controls updating at 44 Hz at a steady 60 fps.
- Editor: **Monaco**, connected to the bundled TypeScript language server ([ADR-0013](../adr/0013-typescript-native-sidecar.md)) with the `@iridian-dmx/sdk` typings and the project's own files, so autocomplete matches what VS Code shows.
- Panels, docked with **dockview**. The layout is saved per user, as `layout.json` in the app's config directory (`~/Library/Application Support/io.github.esaiaswestberg.iridian/` on macOS):
  - Surfaces (tabs)
  - Editor
  - 3D view / 2D plan
  - Timeline
  - Programmer
  - Playback (effects and cue stacks)
  - Fixtures and groups
  - DMX monitor
  - Outputs and devices
  - RDM
  - Log and errors
  - Library browser

## Appearance and keyboard

The settings (⌘,) have a theme and a size, kept in `settings.json` next to `layout.json`. Every color in the window is a CSS variable in `styles.css`. The **low-light theme**, which is also in the View menu, sets them to dim, warm colors on black, and darkens what has colors of its own, such as the stage and the controls. It changes nothing that is sent. The size is the zoom of the web view, from 75 % to 200 %, with ⌘+, ⌘- and ⌘0.

Everything that a show needs can be done from the keyboard:

| Keys | |
| --- | --- |
| ⌘↩, ⇧⌘↩ | GO and BACK, of the cue stack that was operated last, or else the first. Not while typing text |
| ⌘1 to ⌘9 | Shows a panel, and moves the keyboard to it. The Panels menu says which |
| ⌘L, ⇧⌘L | Show Lock, and Apply |
| ⌘B, ⇧⌘R, ⇧⌘E | [Panic controls](#panic-controls) |
| ⇥, ␣, arrow keys | Moves between controls, presses them and changes their values |

Keys that code gives to [controls](../guide/controls.md) work everywhere except while typing.

## Projects

One project is open at a time. Opening another closes the first, so that the two never send at the same time, but only once the new project's manifest has been read without errors. The last ten are remembered, in `recent.json` next to `layout.json`. A path given on the command line is opened at launch.

**File → New Project…** writes the template of `@iridian-dmx/create` (in `packages/create/template`) into a new folder and opens it. It leaves out the template's `tsconfig.json`, as opening the project writes one that uses the typings that come with the app.

While a project is open, macOS is told not to slow the app down (App Nap) or go to sleep.

## Recovery

While a project is open, `recovery.json` next to `layout.json` says how it is doing, once a second if that has changed. `recovery-code.json` has the code that is running, if Show Lock is on. Both are written on a thread of their own, and deleted when the project is closed or the app quits. If `recovery.json` is there at launch, and the process that wrote it is not, the app has crashed, and [carries on](../guide/show-lock.md#after-a-crash). If it makes no sense, it is moved out of the way. The engine restores effects, cue stacks and so on in a single frame, right after what the code does when it loads.

Reports of crashes and of panics are in `crash-reports` in the same folder. Panics of the engine and of outputs are written by another thread, so reporting them delays nothing. Nothing is ever sent.

## Fixtures

Lists the fixtures with their patch, mode, position, tags and the values they have right now, next to the groups. It can be sorted, filtered by text, and limited to a group. Clicking a fixture opens its code, and so does `</>` next to a group.

## Playback

Lists the cue stacks, with the current cue, the next one, how far the fade is, GO and BACK. Clicking a cue goes to it. Below are the effects, which can be started and stopped. All of it goes straight to the engine, so it works even if the code hangs.

## Stage

The 3D view. See [Visualizer](visualizer.md). How it is looked at, such as the cameras that were saved, is kept in the project's `.iridian/stage.json`.

## Programmer

Sets fixtures by hand, for focusing and testing. Select fixtures, cells or groups, and set what they can do. What is set is on top of everything else until it is cleared, also when the code changes or hangs, as the engine keeps it by the ids of fixtures. The status bar says so while there is anything, and in Show Lock the panel is marked as live.

**Export as code** turns what is set on the selection, or on everything if there is none, into code to paste into a cue or anywhere else.

## RDM

Lists [RDM](../guide/outputs.md#rdm) devices next to the fixtures that they are, going by universe and address, and says what does not match. The app compares them whenever the panel asks, four times a second while it is visible, which sends nothing. Devices are only asked or told something when the user clicks.

## Editor

Edits the project's files. Folders and files that start with a dot are left out, and so is `node_modules`, but following a definition into them works, to read. Files are saved with ⌘S, and then reload like those saved elsewhere.

- The language server runs in a process of its own with a low priority, and is started again if it stops. Iridian only relays messages. Monaco's own language server client was not used: it needs every file to be loaded before it can go to a definition, and completions, hovers, parameter hints, definitions and diagnostics are all that Monaco needs.
- Files that are changed elsewhere are read again, every second while the panel is visible. If they have changes that are not saved as well, the user chooses which version to keep. Saving never overwrites what somebody else has changed without asking.
- Changes that are not saved are kept when the project or the app is closed, and are back the next time.
- `↗` opens the file in VS Code, Cursor or Zed (whichever is installed first in that order) or else in the default text editor.

## Log

Shows what scripts write with `console`, and errors from loading and running them. It can be limited to a level and filtered by text. Clicking a location shows it in the editor.

## IPC

- **Commands** (UI → core): Tauri `invoke`. Examples: set a control value, programmer edits, transport, apply in Show Lock, open a project.
- **State** (core → UI): an initial snapshot, then diffs at most every 16 ms over a Tauri channel. High-rate binary data (visual frames, DMX monitor) uses dedicated binary channels.
- The UI never computes show logic. A control the user moves sends a command, and the authoritative value comes back from the core.

## Show Lock

A banner with what [Show Lock](../guide/show-lock.md) keeps from being applied, a comparison with the code that is running, and Apply. The session decides what runs, not the UI: it keeps the files that it loaded, watches those on disk, and on Apply has their types checked in another process, loads them into a new isolate, makes sure that the files are still those that were checked, and only then replaces the running code. Frames are output all the while.

## AI integration

Turned on in the settings, which also have its port and the configuration to paste into clients. While it is on, the app has an MCP server on `127.0.0.1` for AI assistants that program the open project ([ADR-0027](../adr/0027-mcp-server.md), [guide](../guide/ai-assistants.md)). It runs on threads of its own, in `iridian-mcp`, and reaches the rest of the app as the UI does.

- **Writes** go to disk and reload as a save does. When an assistant changes several files at once, the session holds reloads until it is done, and then loads once. The result of the load, with the errors and warnings that were logged meanwhile, is what the assistant is told.
- **The editor** tells the core which files have changes that are not saved, and writes to those are refused.
- **Deleting a file** asks with a native dialog, which works while the window is busy.
- **Show Lock** turns every tool off. The docs and typings stay readable.

The token is in `mcp-token` next to `settings.json`, readable only by the user. The `iridian` command in the app's bundle reads it and the port from there, for `iridian mcp`.

## Status bar

Shows mode (Programming or Show Lock), engine fps and late frames, script load (ms/frame), the output status per driver, the clock source and timecode, the tempo source and BPM, and the MIDI/OSC activity LEDs. So far there is the mode, the engine's frame rate, late frames and how long a frame takes on average (pointing at it gives the 99th percentile, the worst frame and how much of each frame's time is left, since the project was opened), how long the script took to load or whether that failed, the clock source and timecode, the tempo, an LED per output, and whether an AI assistant is connected.

## Panic controls

These are always visible. They are in the menu bar too, with shortcuts that work even if the UI is stuck. While a project is open, other shortcuts also work while another app is in front:

- **Blackout** (toggle, ⌘B, or ⌃⌥⌘B anywhere)
- **Release all** (stops effects, releases cue stacks, clears the programmer, ⇧⌘R, or ⌃⌥⌘R anywhere). It is done at once, by the engine, so it also works if the code hangs. What code sets in layers stays.
- **Output enable** (stop sending, ⇧⌘E, or ⌃⌥⌘E anywhere)

The ones that work anywhere can be changed or turned off in the settings (⌘,). They need at least two of ⌃, ⌥ and ⌘, so that they do not take over what other apps use. `settings.json` next to `layout.json` has them.

They do not go through the window, which runs in a process of its own, and take no locks, so they also work while a project is being opened or closed. If the window's process crashes, it is loaded again, and the show carries on.
