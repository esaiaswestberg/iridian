// Checks that the TypeScript in the guides compiles, as if each guide were one file. What a guide
// needs but does not explain can go in an HTML comment. What does not work yet is marked with
// ```ts not-yet.

import console from 'node:console'
import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { exit } from 'node:process'
import ts from 'typescript'

const guides = [
  'controls',
  'cues',
  'effects',
  'fixtures',
  'groups',
  'inputs',
  'show-lock',
  'stage',
  'timeline',
]

const root = dirname(import.meta.dirname)
// A project that has all the packages.
const project = join(root, 'examples/basic-rig')

/** The code in a guide. Everything else is left blank, so that lines keep their numbers. */
function code(markdown) {
  let inside = false
  const lines = markdown.split('\n').map((line) => {
    if (line.startsWith('```')) {
      inside = !inside && line.trim() === '```ts'
      return ''
    }
    return inside ? line : ''
  })
  return [...lines, 'export {}'].join('\n')
}

const config = ts.readConfigFile(join(project, 'tsconfig.json'), ts.sys.readFile)
const { options } = ts.parseJsonConfigFileContent(config.config, ts.sys, project)

// These files are never written. They say where imports are looked for.
const files = new Map(
  guides.map((guide) => {
    const text = readFileSync(join(root, `docs/guide/${guide}.md`), 'utf8')
    return [join(project, `src/${guide}-guide.ts`), code(text)]
  }),
)

const host = ts.createCompilerHost(options)
const { fileExists, readFile, getSourceFile } = host
host.fileExists = (path) => files.has(path) || fileExists(path)
host.readFile = (path) => files.get(path) ?? readFile(path)
host.getSourceFile = (path, ...rest) => {
  const text = files.get(path)
  return text === undefined
    ? getSourceFile(path, ...rest)
    : ts.createSourceFile(path, text, ...rest.slice(0, 1))
}

const program = ts.createProgram([...files.keys()], options, host)
const errors = ts.getPreEmitDiagnostics(program)
for (const { file, start, messageText } of errors) {
  const line = file ? file.getLineAndCharacterOfPosition(start ?? 0).line + 1 : 0
  const name = file?.fileName.replace(/.*\/([\w-]+)-guide\.ts$/, 'docs/guide/$1.md')
  console.error(`${name}:${line}: ${ts.flattenDiagnosticMessageText(messageText, '\n')}`)
}
if (errors.length > 0) exit(1)
console.log(`The code in ${guides.length} guides compiles`)
