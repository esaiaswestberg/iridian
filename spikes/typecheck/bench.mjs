// Compares ways to type-check a show: TypeScript 7's native language server and TypeScript 6 on Node.
import { execFileSync, spawn } from 'node:child_process'
import { readFileSync, readdirSync, writeFileSync } from 'node:fs'
import { performance } from 'node:perf_hooks'
import {
  createMessageConnection,
  StreamMessageReader,
  StreamMessageWriter,
} from 'vscode-jsonrpc/node'
import getExePath from './node_modules/typescript7/lib/getExePath.js'
import ts from 'typescript'
import { generate, project } from './generate.mjs'

const native = getExePath()
const stats = (name, v) => {
  v.sort((a, b) => a - b)
  const at = (p) => v[Math.round((v.length - 1) * p)].toFixed(1).padStart(8)
  console.log(
    `  ${name.padEnd(44)} n=${String(v.length).padEnd(4)} p50 ${at(0.5)}  p99 ${at(0.99)}  max ${at(1)} ms`,
  )
}
const timed = async (fn) => {
  const t = performance.now()
  const r = await fn()
  return [performance.now() - t, r]
}
const rss = (pid) =>
  `${Math.round(+execFileSync('ps', ['-o', 'rss=', '-p', String(pid)]) / 1024)} MB`
const file = (n) => `${project}src/${n}.ts`
const names = () => readdirSync(`${project}src`).map((f) => f.slice(0, -3))

// Edits alternate between a type error and a valid line, so every result can be checked.
const edit = (source, i) =>
  `${source}${i % 2 ? `\nconst bad${i}: number = 'oops'` : `\nconst ok${i}: number = ${i}`}\n`

async function batch() {
  console.log('whole project, cold process:')
  for (const [name, cmd, args] of [
    ['TypeScript 7, native', native, []],
    ['TypeScript 6, on Node', process.execPath, ['node_modules/typescript/bin/tsc']],
  ]) {
    const v = []
    for (let i = 0; i < 15; i++)
      v.push((await timed(() => execFileSync(cmd, [...args, '-p', project])))[0])
    stats(name, v)
  }
  writeFileSync(file('broken'), `import { master } from './surfaces'\nmaster.value = 'loud'\n`)
  try {
    execFileSync(native, ['-p', project])
    console.log('  MISSED the error')
  } catch (e) {
    console.log(`  error found: ${e.stdout.toString().trim()}`)
  }
  generate()
}

async function lsp() {
  console.log('TypeScript 7 language server:')
  const child = spawn(native, ['--lsp', '--stdio'], { stdio: ['pipe', 'pipe', 'ignore'] })
  const c = createMessageConnection(
    new StreamMessageReader(child.stdout),
    new StreamMessageWriter(child.stdin),
  )
  c.onRequest('workspace/configuration', (p) => p.items.map(() => null))
  c.onRequest('client/registerCapability', () => null)
  c.onRequest(() => null)
  c.listen()
  const uri = (n) => `file://${file(n)}`
  const pull = async (n) =>
    (await c.sendRequest('textDocument/diagnostic', { textDocument: { uri: uri(n) } })).items
  const open = (n) =>
    c.sendNotification('textDocument/didOpen', {
      textDocument: {
        uri: uri(n),
        languageId: 'typescript',
        version: 1,
        text: readFileSync(file(n), 'utf8'),
      },
    })

  const [start] = await timed(async () => {
    const init = await c.sendRequest('initialize', {
      processId: process.pid,
      rootUri: `file://${project}`,
      workspaceFolders: [{ uri: `file://${project}`, name: 'show' }],
      capabilities: {
        textDocument: { diagnostic: {}, completion: {}, hover: { contentFormat: ['plaintext'] } },
        workspace: { didChangeWatchedFiles: { dynamicRegistration: true } },
      },
    })
    console.log('  diagnosticProvider:', JSON.stringify(init.capabilities.diagnosticProvider))
    await c.sendNotification('initialized', {})
    await open('part20')
    const d = await pull('part20')
    if (d.length) throw new Error(JSON.stringify(d))
  })
  stats('start to first diagnostics', [start])
  const all = async () => {
    let n = 0
    for (const r of await Promise.all(names().map(pull))) n += r.length
    return n
  }
  stats('every file, first time', [(await timed(all))[0]])

  let version = 1
  const run = async (label, name, count, check) => {
    const source = readFileSync(file(name), 'utf8')
    await open(name)
    const v = []
    for (let i = 0; i < count; i++) {
      const [ms, found] = await timed(async () => {
        await c.sendNotification('textDocument/didChange', {
          textDocument: { uri: uri(name), version: ++version },
          contentChanges: [{ text: edit(source, i) }],
        })
        return check(name)
      })
      if (found !== i % 2) throw new Error(`${label}: expected ${i % 2} errors, got ${found}`)
      v.push(ms)
    }
    await c.sendNotification('textDocument/didChange', {
      textDocument: { uri: uri(name), version: ++version },
      contentChanges: [{ text: source }],
    })
    stats(label, v)
  }
  const one = async (n) => (await pull(n)).filter((d) => d.severity === 1).length
  const every = async () => (await Promise.all(names().map(one))).reduce((a, b) => a + b, 0)
  await run('edit one file, check that file', 'part10', 100, one)
  await run('edit one file, check every file', 'part10', 40, every)
  await run('edit shared definitions, check every file', 'definitions', 40, every)

  // Edits made outside Iridian, such as in VS Code.
  const part = file('part30')
  const source = readFileSync(part, 'utf8')
  const v = []
  for (let i = 0; i < 20; i++) {
    writeFileSync(part, edit(source, i))
    const [ms, n] = await timed(async () => {
      await c.sendNotification('workspace/didChangeWatchedFiles', {
        changes: [{ uri: uri('part30'), type: 2 }],
      })
      return one('part30')
    })
    if (n !== i % 2) throw new Error(`watched file: expected ${i % 2}, got ${n}`)
    v.push(ms)
  }
  writeFileSync(part, source)
  stats('edit on disk, check that file', v)

  const text = readFileSync(file('part20'), 'utf8')
  const lines = text.split('\n')
  const line = lines.findIndex((l) => l.startsWith('heads0.dimmer'))
  const completions = []
  let labels
  for (let i = 0; i < 50; i++) {
    const [ms, r] = await timed(() =>
      c.sendRequest('textDocument/completion', {
        textDocument: { uri: uri('part20') },
        position: { line, character: 7 },
        context: { triggerKind: 2, triggerCharacter: '.' },
      }),
    )
    labels = (r.items ?? r).map((x) => x.label)
    completions.push(ms)
  }
  stats('completion after "heads0."', completions)
  console.log(`  completions: ${labels.slice(0, 20).join(', ')}`)
  console.log(`  memory: ${rss(child.pid)}`)
  child.kill()
}

async function node() {
  console.log('TypeScript 6 language service, on Node:')
  const versions = new Map()
  const overlay = new Map()
  const config = ts.parseJsonConfigFileContent(
    JSON.parse(readFileSync(`${project}tsconfig.json`, 'utf8')),
    ts.sys,
    project,
  )
  const host = {
    ...ts.sys,
    getScriptFileNames: () => config.fileNames,
    getScriptVersion: (f) => String(versions.get(f) ?? 0),
    getScriptSnapshot: (f) => {
      const s = overlay.get(f) ?? ts.sys.readFile(f)
      return s === undefined ? undefined : ts.ScriptSnapshot.fromString(s)
    },
    getCompilationSettings: () => config.options,
    getCurrentDirectory: () => project,
    getDefaultLibFileName: ts.getDefaultLibFilePath,
  }
  const service = ts.createLanguageService(host)
  const one = (n) =>
    service.getSyntacticDiagnostics(file(n)).length + service.getSemanticDiagnostics(file(n)).length
  const every = () => names().reduce((a, n) => a + one(n), 0)
  stats('first diagnostics', [(await timed(() => one('part20')))[0]])
  stats('every file, first time', [(await timed(every))[0]])
  for (const [label, name, count, check] of [
    ['edit one file, check that file', 'part10', 100, () => one('part10')],
    ['edit one file, check every file', 'part10', 40, every],
    ['edit shared definitions, check every file', 'definitions', 40, every],
  ]) {
    const source = readFileSync(file(name), 'utf8')
    const v = []
    for (let i = 0; i < count; i++) {
      const [ms, n] = await timed(() => {
        overlay.set(file(name), edit(source, i))
        versions.set(file(name), (versions.get(file(name)) ?? 0) + 1)
        return check()
      })
      if (n !== i % 2) throw new Error(`${label}: expected ${i % 2}, got ${n}`)
      v.push(ms)
    }
    overlay.delete(file(name))
    versions.set(file(name), versions.get(file(name)) + 1)
    stats(label, v)
  }
  console.log(`  memory: ${rss(process.pid)}`)
}

generate()
await batch()
await lsp()
await node()
