# ADR-0002: App shell: Tauri with a web UI

- **Status:** Accepted
- **Date:** 2026-12-06

## Context

We need a desktop app with a code editor, a 3D view, and dense control surfaces. The core is Rust. Electron, native UI (Qt, SwiftUI, egui) and a browser-served UI were considered.

## Decision

Use **Tauri 2**. The Rust core runs in-process, and the UI is web technology rendered in the system WebView.

## Consequences

- Small binaries. Monaco and three.js are available.
- WKWebView performance and its WebGPU availability on macOS must be checked by the M0 visualizer spike.
- A future browser-based remote can reuse UI components.
