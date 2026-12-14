// Checks that the TypeScript in the guides compiles, as if each guide were one file. What a guide
// needs but does not explain can go in an HTML comment. What does not work yet is marked with
// ```ts not-yet.

import console from 'node:console'
import { readdirSync, readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { exit } from 'node:process'
import ts from 'typescript'

// Every page of the guide, the READMEs and the guide for AI assistants, by their paths.
const guides = [
  ...readdirSync(join(dirname(import.meta.dirname), 'docs/guide'))
    .filter((file) => file.endsWith('.md'))
    .map((file) => `docs/guide/${file}`),
  'README.md',
  'packages/sdk/README.md',
  'packages/fixtures-generic/README.md',
  'crates/iridian-mcp/guide/authoring.md',
]

const root = dirname(import.meta.dirname)
// A project that has all the packages.
const project = join(root, 'examples/basic-rig')

/**
 * The code in a guide, by file. A block that starts with a comment that names a file, such as
 * `// rig.ts`, is that file, next to the guide's other files; a name with a folder in it, such as
 * `// node_modules/x/index.d.ts`, is from the project. Everything else is one file. Everything else is
 * left blank, so that lines keep their numbers.
 */
function code(guide, markdown) {
  const all = markdown.split('\n')
  const blank = () => all.map(() => '')
  const main = join(project, `src/${guide}/guide.ts`)
  const found = new Map([[main, blank()]])
  let file = null
  all.forEach((line, i) => {
    if (line.startsWith('```')) {
      file = file === null && line.trim() === '```ts' ? main : null
      if (file === main) {
        const name = /^\/\/ ([\w./@-]+\.ts)$/.exec(all[i + 1] ?? '')?.[1]
        if (name) {
          file = name.includes('/') ? join(project, name) : join(project, `src/${guide}`, name)
          if (!found.has(file)) found.set(file, blank())
        }
      }
      return
    }
    if (file !== null) found.get(file)[i] = line
  })
  return [...found].map(([path, lines]) => [
    path,
    path.endsWith('.d.ts') ? lines.join('\n') : [...lines, 'export {}'].join('\n'),
  ])
}

const config = ts.readConfigFile(join(project, 'tsconfig.json'), ts.sys.readFile)
const { options } = ts.parseJsonConfigFileContent(config.config, ts.sys, project)

// These files are never written. They say where imports are looked for.
const guideOf = new Map()
const files = new Map(
  guides.flatMap((guide) => {
    const text = readFileSync(join(root, guide), 'utf8')
    return code(guide.replaceAll('/', '-').slice(0, -'.md'.length), text).map(([path, source]) => {
      guideOf.set(path, guide)
      return [path, source]
    })
  }),
)
const folders = new Set(
  [...files.keys()].flatMap((path) => {
    const parents = []
    for (let folder = dirname(path); folder.startsWith(project); folder = dirname(folder))
      parents.push(folder)
    return parents
  }),
)

const host = ts.createCompilerHost(options)
const { fileExists, readFile, getSourceFile, directoryExists } = host
host.fileExists = (path) => files.has(path) || fileExists(path)
host.directoryExists = (path) =>
  folders.has(path) || (directoryExists?.(path) ?? ts.sys.directoryExists(path))
host.readFile = (path) => files.get(path) ?? readFile(path)
host.getSourceFile = (path, ...rest) => {
  const text = files.get(path)
  return text === undefined
    ? getSourceFile(path, ...rest)
    : ts.createSourceFile(path, text, ...rest.slice(0, 1))
}

const program = ts.createProgram(
  [...files.keys()].filter((path) => !path.endsWith('.d.ts')),
  options,
  host,
)
const errors = ts.getPreEmitDiagnostics(program)
for (const { file, start, messageText } of errors) {
  const line = file ? file.getLineAndCharacterOfPosition(start ?? 0).line + 1 : 0
  const guide = file && guideOf.get(file.fileName)
  const name = guide ?? file?.fileName
  console.error(`${name}:${line}: ${ts.flattenDiagnosticMessageText(messageText, '\n')}`)
}
if (errors.length > 0) exit(1)
console.log(
  `The code in ${guides.length - 4} guides, the READMEs and the guide for AI assistants compiles`,
)
