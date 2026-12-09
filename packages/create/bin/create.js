#!/usr/bin/env node
// Makes a new Iridian project, as the getting-started guide describes:
//
//   npx @iridian-dmx/create my-show
//
// With --no-install, it does not install the packages that give an editor Iridian's types.

import { spawnSync } from 'node:child_process'
import console from 'node:console'
import { existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from 'node:fs'
import { basename, dirname, join, relative, resolve } from 'node:path'
import { argv, cwd, env, exit } from 'node:process'

const template = join(dirname(import.meta.dirname), 'template')
const { version } = JSON.parse(
  readFileSync(join(dirname(import.meta.dirname), 'package.json'), 'utf8'),
)

const options = argv.slice(2)
const install = !options.includes('--no-install')
const [folder = 'my-show', ...rest] = options.filter((option) => !option.startsWith('--'))
const unknown = options.filter((option) => option.startsWith('--') && option !== '--no-install')
if (rest.length > 0 || unknown.length > 0) {
  console.error('Usage: npx @iridian-dmx/create [folder] [--no-install]')
  exit(2)
}

const project = resolve(cwd(), folder)
if (existsSync(project) && readdirSync(project).length > 0) {
  console.error(`${folder} is not empty. Choose another name, or a folder that is empty.`)
  exit(1)
}

const name = basename(project)
const values = {
  // As written in Iridian's title bar: my-show is My Show.
  name: name
    .split(/[-_\s]+/)
    .filter(Boolean)
    .map((word) => word[0].toUpperCase() + word.slice(1))
    .join(' '),
  package: name.toLowerCase().replace(/[^a-z0-9._-]+/g, '-'),
  version,
}

/** Copies the template, filling in what is between {{ and }}. */
function copy(from, to) {
  mkdirSync(to, { recursive: true })
  for (const entry of readdirSync(from, { withFileTypes: true })) {
    const source = join(from, entry.name)
    // npm leaves out files named .gitignore, so the template has it without the dot.
    const target = join(to, entry.name === 'gitignore' ? '.gitignore' : entry.name)
    if (entry.isDirectory()) {
      copy(source, target)
    } else {
      const text = readFileSync(source, 'utf8').replace(/\{\{(\w+)\}\}/g, (_, key) => values[key])
      writeFileSync(target, text)
    }
  }
}

copy(template, project)
console.log(`Made ${values.name} in ${project}`)

if (install) {
  // The one that ran this, such as pnpm for pnpm create.
  const manager = (env.npm_config_user_agent ?? 'npm').split('/')[0]
  console.log(`Installing Iridian's types with ${manager}…`)
  const result = spawnSync(manager, ['install'], { cwd: project, stdio: 'inherit' })
  if (result.status !== 0) {
    console.error(
      `${manager} install failed. The project is there; run it again in ${folder} later.`,
    )
  }
}

const place = relative(cwd(), project) || '.'
console.log(`
Next:
  1. In Iridian, choose File → Open Project… and select ${place}.
  2. Change src/main.ts in your editor and save. Iridian runs it at once.`)
