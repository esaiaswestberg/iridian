# Repository layout

Iridian is a single monorepo containing a Cargo workspace and a pnpm workspace.

```
iridian/
├── Cargo.toml                 # Cargo workspace
├── package.json               # pnpm workspace root
├── pnpm-workspace.yaml
├── crates/
│   ├── iridian-core/
│   ├── iridian-engine/
│   ├── iridian-fixtures/
│   ├── iridian-import/
│   ├── iridian-script/
│   ├── iridian-io-dmx/
│   ├── iridian-io-input/
│   ├── iridian-audio/
│   ├── iridian-project/
│   ├── iridian-show/
│   ├── iridian-mcp/           # the MCP server for AI assistants, and the guide for them in guide/
│   └── iridian-cli/           # headless runner for tests/benchmarks: `iridian run <project> --offline`, `iridian import <file>`, and `iridian mcp`, which ships in the app
├── app/
│   ├── src-tauri/             # iridian-app crate (Tauri)
│   └── src/                   # web UI
├── packages/
│   ├── sdk/                   # @iridian-dmx/sdk
│   ├── create/                # @iridian-dmx/create
│   └── fixtures-generic/      # @iridian-dmx/fixtures-generic
├── examples/                  # example show projects (also used as integration tests)
├── benchmarks/                # large projects, and how fast the engine is
├── docs/
└── .github/
```

## Tooling

- Rust stable, `cargo fmt`, `clippy -D warnings`, `cargo nextest`.
- Node LTS, pnpm, TypeScript strict, ESLint (typescript-eslint) and Prettier. TypeScript stays on 6.0 until typescript-eslint supports 7.
- CI (GitHub Actions, macOS runners): build, test, lint, and type-check the examples. A Linux runner checks that the engine has not become [slower](engine.md#scale).
