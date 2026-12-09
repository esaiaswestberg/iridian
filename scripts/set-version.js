// Gives the app and the npm packages one version, as a release needs. Fixture packages are checked
// against the version of the SDK, so it has to be the app's.
//
//   node scripts/set-version.js 1.0.0

import console from 'node:console'
import { readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { argv, exit } from 'node:process'

const version = argv[2]
if (!/^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?$/.test(version ?? '')) {
  console.error('node scripts/set-version.js <version, such as 1.0.0>')
  exit(2)
}
const root = dirname(import.meta.dirname)

const cargo = join(root, 'Cargo.toml')
const manifest = readFileSync(cargo, 'utf8')
const workspace = /(\[workspace\.package\][^[]*?\nversion = ")[^"]*(")/
if (!workspace.test(manifest)) {
  console.error('Cargo.toml has no version in [workspace.package]')
  exit(1)
}
writeFileSync(cargo, manifest.replace(workspace, `$1${version}$2`))

// The crates name the versions of each other that they need, which have to move along.
const internal = /(iridian-[a-z-]+ = \{ version = ")[^"]*(", path = )/g
for (const folder of ['crates', 'app']) {
  for (const entry of readdirSync(join(root, folder), { withFileTypes: true })) {
    const path = join(root, folder, entry.name, 'Cargo.toml')
    if (!entry.isDirectory()) continue
    let text
    try {
      text = readFileSync(path, 'utf8')
    } catch {
      continue
    }
    writeFileSync(path, text.replace(internal, `$1${version}$2`))
  }
}

for (const name of ['sdk', 'fixtures-generic', 'create']) {
  const path = join(root, 'packages', name, 'package.json')
  const json = JSON.parse(readFileSync(path, 'utf8'))
  json.version = version
  writeFileSync(path, `${JSON.stringify(json, null, 2)}\n`)
}
console.log(`Version ${version}. Run cargo update --workspace for Cargo.lock.`)
