# AI assistants

An AI assistant, such as Claude Code or Claude Desktop, can help you program a show. Iridian gives it the docs and the SDK's typings, and lets it read and change the files of the project that is open in the app. It programs only: it never operates the show, and a show runs exactly as it would without it.

It works through the [Model Context Protocol](https://modelcontextprotocol.io) (MCP), which other assistants speak too. See [ADR-0027](../adr/0027-mcp-server.md) for how it is built.

## Turning it on

AI integration is off until you turn it on, in the settings (⌘,) under **AI integration**. Iridian then listens on `127.0.0.1`, port 47323 unless you choose another, for assistants on this Mac only. **Show the configuration for clients** gives what to paste into them.

- **Claude Code:** run the `claude mcp add …` command it shows, in a terminal.
- **Claude Desktop:** add what it shows to `claude_desktop_config.json` (Settings → Developer → Edit Config in Claude Desktop), and restart Claude Desktop. It starts the `iridian` command that comes with the app, which passes on to the app what needs it. Claude Desktop can be started before Iridian: the command finds the app when it is needed.
- **Other MCP clients:** the server is at `http://127.0.0.1:47323/mcp`, and every request needs the header `Authorization: Bearer <token>`. For clients that only start servers on stdio, the command is `/Applications/Iridian.app/Contents/MacOS/iridian mcp`.

The configuration for Claude Code contains a **token**. Whoever has it can change your shows while the app runs, so keep it to yourself. **Make a new one** replaces it, and assistants with the old one are no longer answered. Requests from web pages are always refused.

Iridian must be running with AI integration on for an assistant to read or change the project. Otherwise the tools say so, and the assistant can only read the docs. Changing the port or making a new token takes effect at once, for Claude Desktop too. For Claude Code, which has both in its configuration, remove the old server (`claude mcp remove iridian`) and run the new `claude mcp add …` command.

## What an assistant can do

- **Learn Iridian:** it reads this guide, a guide written for assistants, and the typings of the SDK, and can search them. It also sees the fixture types of the open project, with their modes and channels.
- **Read and change files** of the open project, and nothing outside its folder. It does not change files in hidden folders, such as `.git` and `.iridian`, or in `node_modules`.
- **See whether its changes load.** Every change reloads the show as if you had saved it, and the assistant is told whether the code loaded, with the errors if not. If it fails, the last version that worked keeps running, as always.

When it changes several files that belong together, the show reloads once, when it is done, so that it never runs half of the change.

- **Check its work.** It sees type errors, what the code logged, and the values of fixtures' attributes and DMX channels. It takes pictures of the 3D view, from the stage view's cameras, those you saved, or anywhere else, whether the stage panel is open or not.
- **Look ahead.** It can see the show at any time of the transport, or a section of it as a sheet of pictures, worked out from the code on disk without sending anything. The show that runs is not touched.
- **Play it for you.** It can play, pause and move the transport, and loop a section while it works on it, so that you can watch, with audio and, if the outputs are on, the real fixtures.

## What it cannot do

- **Anything in Show Lock.** Every tool refuses while Show Lock is on, so nothing can change a show that is running, or move its transport.
- **Move a transport that follows timecode.** It goes where the timecode says. The assistant looks at other times offline instead.
- **Change a file that you are editing.** If a file has changes in the editor that are not saved, the assistant is told to ask you to save or revert it first.
- **Delete a file without asking you.** Iridian asks in the app, and if you do not answer within a minute, the file stays.
- **Undo.** Changes go straight to disk. Use git, or the editor's history, to go back.

## While it is connected

The status bar shows **AI connected** while an assistant is using Iridian. Clicking it turns AI integration off, which disconnects every assistant at once.

## Asking for help

Assistants that support MCP prompts offer **program-show**, which tells them how to start. Otherwise, a request such as "add a fader for the wash dimmers to the main surface" is enough: the assistant reads the project before it changes anything.
