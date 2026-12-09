// Runs a show for hours while doing what a gig does to it: moves its controls over OSC, now and then
// changes its code so that it is loaded again, and writes down how much memory Iridian uses.
//
//   node scripts/soak.js <project> <hours> <output folder> <pid of the window's WebContent process>
//
// The project is benchmarks/soak, opened in the app, which listens for OSC on 127.0.0.1:9100. Run
// sacn_receiver alongside to see what Iridian sends. Everything stays on this computer.

import console from 'node:console'
import { Buffer } from 'node:buffer'
import { execFileSync } from 'node:child_process'
import { createSocket } from 'node:dgram'
import { appendFileSync, mkdirSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { argv, exit } from 'node:process'
import { setTimeout as sleep } from 'node:timers/promises'

const [project, hours, output, web] = argv.slice(2)
if (!project || !hours || !output || !web) {
  console.error('node scripts/soak.js <project> <hours> <output folder> <WebContent pid>')
  exit(2)
}
const end = Date.now() + Number(hours) * 3600e3
mkdirSync(output, { recursive: true })
const events = join(output, 'events.csv')
const memory = join(output, 'memory.csv')
writeFileSync(events, 'time,event\n')
writeFileSync(memory, 'time,app_mb,web_mb,checker_mb\n')

const log = (event) => appendFileSync(events, `${new Date().toISOString()},${event}\n`)
const random = (from, to) => from + Math.random() * (to - from)
/** Waits, but not past the end. */
const wait = (ms) => sleep(Math.max(0, Math.min(ms, end - Date.now())))

/** An OSC message with one float. */
function message(address, value) {
  const pad = (bytes) => Buffer.concat([bytes, Buffer.alloc(4 - (bytes.length % 4))])
  const number = Buffer.alloc(4)
  number.writeFloatBE(value)
  return Buffer.concat([pad(Buffer.from(address)), pad(Buffer.from(',f')), number])
}

const socket = createSocket('udp4')
const send = (address, value) => {
  socket.send(message(address, value), 9100, '127.0.0.1')
  log(`${address} ${value.toFixed(3)}`)
}

/** The pids of the processes whose command lines contain this. */
function pids(pattern) {
  const lines = execFileSync('ps', ['-axo', 'pid=,command='], { encoding: 'utf8' }).split('\n')
  return lines.filter((line) => line.includes(pattern)).map((line) => line.trim().split(/\s+/)[0])
}

/**
 * The memory that macOS counts against processes, in MB, as Activity Monitor shows it. Their resident
 * memory would go down when macOS compresses what a process has not touched lately.
 */
function megabytes(processes) {
  const units = { B: 1 / 1024 ** 2, KB: 1 / 1024, MB: 1, GB: 1024 }
  let total = 0
  for (const pid of processes) {
    try {
      const text = execFileSync('footprint', ['-p', pid], { encoding: 'utf8' })
      const [, amount, unit] = /phys_footprint: ([\d.]+) (\w+)/.exec(text) ?? []
      total += Number(amount) * (units[unit] ?? NaN)
    } catch {
      // It has ended, as the type checker does now and then.
    }
  }
  return total.toFixed(1)
}

async function inputs() {
  while (Date.now() < end) {
    await wait(random(500, 8000))
    const what = Math.floor(random(0, 5))
    if (what === 0) send('/soak/master', random(0, 1))
    if (what === 1) send('/soak/speed', random(0, 1))
    if (what === 2) {
      send('/soak/flash', 1)
      await wait(random(50, 1000))
      send('/soak/flash', 0)
    }
    if (what === 3) {
      send('/soak/go', 1)
      send('/soak/go', 0)
    }
    if (what === 4) send('/soak/strobe', Math.random() < 0.5 ? 1 : 0)
  }
}

async function reloads() {
  while (Date.now() < end) {
    await wait(random(60e3, 600e3))
    if (Date.now() >= end) break
    const hue = Math.round(random(0, 360))
    writeFileSync(
      join(project, 'src/reloaded.ts'),
      `// scripts/soak.js rewrites this file now and then, so that the code is loaded again.\nexport const hue = ${hue}\n`,
    )
    log(`reload hue=${hue}`)
  }
}

async function samples() {
  while (Date.now() < end) {
    // The app, its window and the type checker, which have processes of their own.
    const app = megabytes(pids('Iridian.app/Contents/MacOS/iridian-app'))
    const checker = megabytes(pids('Iridian.app/Contents/Resources/typescript/tsc'))
    const window = megabytes([web])
    appendFileSync(memory, `${new Date().toISOString()},${app},${window},${checker}\n`)
    await wait(60e3)
  }
}

log('start')
await Promise.all([inputs(), reloads(), samples()])
log('end')
socket.close()
