// Gathers what the app is bundled with: the TypeScript compiler, and the SDK's typings for it.
import { execFileSync } from 'node:child_process'
import { cpSync, existsSync, mkdirSync, readdirSync, rmSync } from 'node:fs'
import { dirname, join } from 'node:path'
import process from 'node:process'
import { fileURLToPath } from 'node:url'
// Its package does not export this.
import getExePath from '../node_modules/typescript7/lib/getExePath.js'

const app = join(dirname(fileURLToPath(import.meta.url)), '..')
const resources = join(app, 'src-tauri/resources')

/** Copies some of the files of a folder. */
function copy(from, to, include) {
  rmSync(to, { recursive: true, force: true })
  mkdirSync(to, { recursive: true })
  for (const file of readdirSync(from)) if (include(file)) cpSync(join(from, file), join(to, file))
}

const typescript = dirname(getExePath())
copy(typescript, join(resources, 'typescript'), (file) => file === 'tsc' || file.endsWith('.d.ts'))

// On a Mac, the compiler for both kinds of Mac, so that the app can be universal. pnpm installs both, as
// pnpm-workspace.yaml says.
if (process.platform === 'darwin') {
  const kinds = ['arm64', 'x64'].map((arch) =>
    join(typescript.replaceAll(`darwin-${process.arch}`, `darwin-${arch}`), 'tsc'),
  )
  if (!kinds.every((file) => existsSync(file))) {
    throw new Error('TypeScript for both kinds of Mac is not installed. Run `pnpm install`')
  }
  const output = join(resources, 'typescript/tsc')
  execFileSync('lipo', ['-create', ...kinds, '-output', output])
}

for (const name of ['sdk', 'fixtures-generic']) {
  const dist = join(app, '../packages', name, 'dist')
  const src = join(app, '../packages', name, 'src')
  if (!existsSync(join(dist, 'index.d.ts'))) {
    throw new Error(`@iridian-dmx/${name} has not been built. Run \`pnpm -r build\` first`)
  }
  // There may be files of earlier builds.
  copy(
    dist,
    join(resources, 'types', name),
    (file) => file.endsWith('.d.ts') && existsSync(join(src, file.replace('.d.ts', '.ts'))),
  )
}
