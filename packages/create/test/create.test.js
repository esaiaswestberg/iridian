import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, readFileSync, symlinkSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import test from 'node:test'

const create = join(dirname(import.meta.dirname), 'bin/create.js')
const packages = dirname(dirname(import.meta.dirname))
const tsc = join(dirname(packages), 'node_modules/typescript/bin/tsc')

test('makes the project of the getting-started guide, and its code type-checks', () => {
  const folder = mkdtempSync(join(tmpdir(), 'iridian-create-'))
  execFileSync('node', [create, 'my-show', '--no-install'], { cwd: folder, stdio: 'pipe' })
  const project = join(folder, 'my-show')

  const manifest = JSON.parse(readFileSync(join(project, 'iridian.json'), 'utf8'))
  assert.equal(manifest.name, 'My Show')
  assert.deepEqual(
    manifest.outputs.map((output) => output.host),
    ['127.0.0.1', '127.0.0.1'],
  )
  const json = JSON.parse(readFileSync(join(project, 'package.json'), 'utf8'))
  assert.equal(json.name, 'my-show')
  assert.match(json.devDependencies['@iridian-dmx/sdk'], /^\^\d/)
  assert.match(readFileSync(join(project, '.gitignore'), 'utf8'), /node_modules/)

  // What npm install would bring, from this repository.
  mkdirSync(join(project, 'node_modules/@iridian-dmx'), { recursive: true })
  for (const name of ['sdk', 'fixtures-generic']) {
    symlinkSync(join(packages, name), join(project, 'node_modules/@iridian-dmx', name))
  }
  execFileSync('node', [tsc, '--project', project], { stdio: 'pipe' })
})

test('leaves a folder that is not empty alone', () => {
  const folder = mkdtempSync(join(tmpdir(), 'iridian-create-'))
  mkdirSync(join(folder, 'taken'))
  writeFileSync(join(folder, 'taken/notes.txt'), 'mine')
  assert.throws(() =>
    execFileSync('node', [create, 'taken', '--no-install'], { cwd: folder, stdio: 'pipe' }),
  )
  assert.equal(readFileSync(join(folder, 'taken/notes.txt'), 'utf8'), 'mine')
})
