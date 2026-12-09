// Gathers what the app is bundled with: the TypeScript compiler, and the SDK's typings for it.
import { cpSync, existsSync, mkdirSync, readdirSync, rmSync } from 'node:fs'
import { dirname, join } from 'node:path'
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
