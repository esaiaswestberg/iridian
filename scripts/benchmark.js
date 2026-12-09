// Checks that the engine has not become slower, with the show in crates/iridian-engine/examples/scale.rs.
//
//   node scripts/benchmark.js            on Linux, with Valgrind, as CI does. Compares with benchmarks/engine.json
//   node scripts/benchmark.js --update   likewise, but writes that file
//
// It counts instructions instead of measuring time, because how long something takes on one of CI's machines
// depends on what else that machine is doing. The count hardly differs from one run to the next.

import { execFileSync, spawnSync } from 'node:child_process'
import console from 'node:console'
import { readFileSync, writeFileSync } from 'node:fs'
import process from 'node:process'
import { URL } from 'node:url'

const FRAMES = 20
/** How much more than before is too much. */
const TOLERANCE = 0.05

const baselineFile = new URL('../benchmarks/engine.json', import.meta.url)
const example = new URL('../target/release/examples/scale', import.meta.url).pathname

function count(frames) {
  const valgrind = ['--tool=cachegrind', '--cache-sim=no', '--cachegrind-out-file=/dev/null']
  const result = spawnSync('valgrind', [...valgrind, example, String(frames)], { encoding: 'utf8' })
  if (result.error) throw result.error
  const instructions = /I\s+refs:\s+([\d,]+)/.exec(result.stderr)
  if (result.status !== 0 || !instructions) throw new Error(result.stderr)
  return Number(instructions[1].replaceAll(',', ''))
}

const build = ['build', '--release', '--locked', '-p', 'iridian-engine', '--example', 'scale']
execFileSync('cargo', build, { stdio: 'inherit' })
const start = count(1)
const perFrame = Math.round((count(1 + FRAMES) - start) / FRAMES)
// The first frame is a part of starting, as it does more than others.
const results = { start, frame: perFrame }

if (process.argv.includes('--update')) {
  writeFileSync(baselineFile, JSON.stringify(results, null, 2) + '\n')
} else {
  const baseline = JSON.parse(readFileSync(baselineFile, 'utf8'))
  console.log('Millions of instructions:')
  for (const [name, result] of Object.entries(results)) {
    const change = result / baseline[name] - 1
    const percent = (change >= 0 ? '+' : '') + (change * 100).toFixed(1)
    const [now, before] = [result, baseline[name]].map((n) => (n / 1e6).toFixed(1))
    console.log(`  ${name}: ${now}, was ${before} (${percent}%)`)
    if (change > TOLERANCE) {
      process.exitCode = 1
      console.error(`::error::The engine has become slower (${name}: ${percent}%)`)
    } else if (change < -TOLERANCE) {
      console.log('  It has become faster. Update benchmarks/engine.json, so that it stays so.')
    }
  }
  if (process.exitCode) console.error('If it is worth it, update benchmarks/engine.json to:')
  console.log(JSON.stringify(results))
}
