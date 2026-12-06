# Spike: type-checking service

The prototype behind [ADR-0013](../../docs/adr/0013-typescript-native-sidecar.md) ([#9](https://github.com/esaiaswestberg/iridian/issues/9)). It generates a 50-module show in `project/`, then compares TypeScript 7's native language server with TypeScript 6 on Node.

```sh
cd spikes/typecheck
pnpm install
node bench.mjs
```
