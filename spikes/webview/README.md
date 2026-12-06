# Spike: WebView performance

Benchmarks that run in a real Tauri window, using WKWebView and Tauri IPC. This is not production code, and it sits outside the main workspaces.

```sh
cd spikes/webview
pnpm install
pnpm spike
```

Results are printed as one JSON object per line. The window floats above everything, including full-screen apps, because macOS throttles hidden windows and spoils the measurements. It closes itself when done.

| Scenario | Findings |
|---|---|
| 300 faders at 44 Hz in React and SolidJS; embedding Monaco and three.js | [ADR-0011](../../docs/adr/0011-react.md) |
