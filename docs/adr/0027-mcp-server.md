# ADR-0027: AI assistants program shows through an MCP server in the app

- **Status:** Accepted
- **Date:** 2026-12-14

## Context

AI assistants such as Claude Code and Claude Desktop can help to program a show, if they can read the docs and the SDK's typings, read and write the project's files, and see what their changes do ([#323](https://github.com/esaiaswestberg/iridian/issues/323)). The Model Context Protocol (MCP) is how these clients are given tools and resources.

What the assistant needs is in the app: the open project, the script runtime with its diagnostics, the engine, the visualizer and the audio. The assistant only programs. It does nothing during a performance, and a show runs exactly as it would without it.

Constraints:

- **Output never stops.** Nothing the assistant does, or fails to do, may hold up the engine, an output or the script thread.
- **Show Lock** ([ADR-0010](0010-show-lock.md)) means that what runs changes only when the user applies it.
- **The project is the user's.** The assistant may change its files, and nothing outside them.
- A server that listens on a port can be reached by other processes on the machine, and by web pages through the browser.

The official Rust SDK, [`rmcp`](https://github.com/modelcontextprotocol/rust-sdk), was looked at in version 3.14.0:

- It implements MCP `2026-07-28`, and negotiates `2025-11-25`, `2025-06-18` and `2025-03-26` with older clients. `2026-07-28` has no sessions: each request stands alone. Older versions keep a session with `Mcp-Session-Id`, which rmcp still serves (`legacy_session_mode`, on by default).
- **Streamable HTTP** (feature `transport-streamable-http-server`) is a tower service, `StreamableHttpService`, that is mounted in an axum router. By default it only accepts the hosts `localhost`, `127.0.0.1` and `::1`, against DNS rebinding. It can reject every request that has an `Origin` header (`enforce_origin_validation`). It has no authentication of its own.
- **stdio** (feature `transport-io`) is `rmcp::transport::stdio()`. The HTTP client, `StreamableHttpClientTransport`, sends a bearer token (`auth_header`).
- There is no proxy between the two. But both are rmcp `Transport`s, and what one side receives is what the other side sends: the messages from the client on stdio are those that the HTTP client sends to a server, and the other way round. A bridge only has to pass messages along, and needs no tools of its own.
- Tools and prompts are declared with macros (`#[tool_router]`, `#[prompt_router]`). Resources and resource templates are methods of `ServerHandler`.

## Options considered

1. **A separate MCP server process,** started by the client, that reads the project from disk. It would work without the app, but could not reach the engine, the runtime, the visualizer or the audio, and would need a second way to talk to the app for everything but files.
2. **An MCP server in the app, over stdio only.** A client starts the process that it talks to, and cannot attach to an app that is already running.
3. **An MCP server in the app, over Streamable HTTP on localhost, with a stdio bridge** for clients that prefer stdio. One server and one code path, with everything the app has.

## Decision

Option 3.

### The server

- **The app hosts it,** built with `rmcp`, as an axum service on a tokio runtime with threads of its own. Its tools reach the rest of the app the way the UI does, through commands and snapshots, and never take a lock that the engine, an output or the script thread waits for. If the server hangs or fails, the show carries on.
- **Off by default.** The user turns on *AI integration* in the settings (⌘,). Until then nothing listens.
- **Streamable HTTP on `127.0.0.1`,** at a fixed port that the settings can change, so that the clients' config stays valid. The default is **47323**. If the port is taken, the settings say so, and the server does not move to another one. The path is `/mcp`.
- **Every MCP version that rmcp negotiates.** Sessions stay on for clients that are older than `2026-07-28`.
- **Clients:** Claude Code over HTTP, and Claude Desktop through the bridge. Anything else that keeps to the spec should work, but these two are tested. claude.ai in a browser calls MCP servers from Anthropic's side, which cannot reach `127.0.0.1`, so it is not a client.

### The bridge

- `iridian mcp`, a subcommand of `iridian-cli`, speaks MCP on stdio and passes every message to the app's server and back, with no tools or state of its own.
- It reads the port and the token from the app's config directory, so the client's config needs neither. `--port` and `IRIDIAN_MCP_TOKEN` override them.
- **The app must be running.** If it is not, or AI integration is off, the bridge tells the client so and offers no tools. There is no mode without the app.
- The app bundle ships the `iridian` binary next to its own, signed and notarised with it ([ADR-0024](0024-packaging.md)), so that the settings can show its path.

### Security

- **A token per install:** 32 random bytes, made when AI integration is first turned on, in `mcp-token` in the app's config directory, readable only by the user. The settings can make a new one, which ends every connection that has the old one. Every request carries it as `Authorization: Bearer …`, and is refused with 401 if it does not. It is checked by a tower layer in front of rmcp, in constant time.
- **Only local requests:** the server binds to `127.0.0.1`, accepts only the hosts rmcp allows by default, and refuses every request that has an `Origin` header, so that no web page can call it, even one that knows the token.
- **The settings show ready-to-paste config** for Claude Code (`claude mcp add` with the URL and the header) and Claude Desktop (the bridge's path).
- **The open project only.** Tools work on the project that the app has open, and take no path to a project. With none open, they return an error.
- **A sandbox for files.** Paths are relative to the project's folder. A tool refuses absolute paths, `..` that leads out, and anything that resolves outside the folder, through a symlink or otherwise. It checks this again just before it reads or writes.
- **Programming mode only.** In Show Lock every tool returns an error that says so, and nothing it would have done happens. Resources and prompts that only give the docs and the SDK's typings stay available, as they touch neither the project nor the show.
- **Asking in the app,** on top of what the client asks: deleting a file, and using a camera (with macOS's own permission for the camera on top). The tool waits for the answer, and is refused if the user says no or does not answer within a minute. Output to hardware in Programming mode is not asked about, as the user turned the outputs on.

### What the user sees

- The **status bar** shows when a client is connected, and has a button that turns AI integration off, which ends every connection at once. With `2026-07-28` there is no lasting connection, so a client counts as connected while it has a session or has made a request in the last 30 seconds.
- There is no log of what the assistant did. Its changes are in the project's files, and git or the editor's history undoes them.

### Writing files

- Writes go to disk, and reload like files saved by hand ([scripting runtime](../architecture/scripting-runtime.md#hot-reload)): code that fails to load leaves the last good code running.
- Changes to several files can be grouped, so that the project reloads once, when they are done, rather than with half of them.
- A write to a file that has changes in the built-in editor that are not saved is refused, and the error says so. The user's work is never overwritten.

## Consequences

- An assistant can use everything that the app has, and later phases (state, renders, transport, audio analysis, RDM, cameras) are tools on the same server.
- The token and the refused `Origin` keep out other users' processes and web pages. They do not keep out a process of the same user, which can read the token as it could read the project. That is the same trust as for the user's own files.
- With AI integration on, any client of the user's that has the token can change the project while the app is in Programming mode. A show in Show Lock cannot be changed by it.
- The app bundle grows by the size of the `iridian` binary.
- The bridge depends on rmcp passing messages through unchanged, with sessions on older MCP versions. Phase 1 tests this with Claude Desktop. If it falls short, the bridge becomes a server of its own that forwards each request.
- Follow-up: phase 1 ([#337](https://github.com/esaiaswestberg/iridian/issues/337)) builds the server, the settings, the status bar, the bridge, the file tools and the docs. The architecture docs gain the server when it is built.
