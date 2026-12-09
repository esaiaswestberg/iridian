# ADR-0025: npm scope @iridian-dmx

- **Status:** Accepted
- **Date:** 2026-12-09

## Context

Shows import Iridian's packages by name, and the SDK is meant to be installed from npm for editors' typings, as are fixture packages. Until now the packages were named `@iridian/sdk`, `@iridian/fixtures-generic` and `@iridian/create`, but the npm scope `@iridian` belongs to someone else, so nothing can be published under it.

Shows written so far import `@iridian/sdk`, `@iridian/sdk/stage` and `@iridian/fixtures-generic`. The app provides these modules itself, so those shows run whatever npm has.

## Options considered

1. **Ask for the `@iridian` scope.** It may never be given, and the packages would wait for it.
2. **Unscoped names, such as `iridian-sdk`.** Anyone can take names next to them, so it is less clear which packages are Iridian's own.
3. **The scope `@iridian-dmx`.** It is free, close to the name, and says what Iridian is for.

## Decision

Option 3. The packages are `@iridian-dmx/sdk` (with `@iridian-dmx/sdk/stage`), `@iridian-dmx/fixtures-generic` and `@iridian-dmx/create`, so a project is created with `npx @iridian-dmx/create`. Everything that Iridian writes or shows uses these names.

The old names stay as aliases, so existing shows keep working unchanged:

- The script runtime maps both `@iridian-dmx/...` and `@iridian/...` to the same built-in modules, also when a fixture package imports them.
- The generated `.iridian/tsconfig.json` lists both names in `paths`, so old projects type-check in the app and in editors.

The `"iridian": { "sdk": ... }` key in fixture packages' `package.json` is not a package name, and stays.

## Consequences

- New projects and documentation use `@iridian-dmx/*`.
- The aliases cost two lines each and are kept for as long as shows may use them. Removing them would break those shows.
- Third-party fixture packages may depend on either name.
