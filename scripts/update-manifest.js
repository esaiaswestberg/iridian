// Writes the `latest.json` that the updater reads, for a universal app.
//
//   node scripts/update-manifest.js <version> <url of the .app.tar.gz> <its .sig file>
import { readFileSync } from 'node:fs'
import console from 'node:console'
import process from 'node:process'

const [version, url, signatureFile] = process.argv.slice(2)
if (!version || !url || !signatureFile) {
  console.error('Usage: node scripts/update-manifest.js <version> <url> <signature file>')
  process.exit(1)
}
const signature = readFileSync(signatureFile, 'utf8').trim()
// The same app for both kinds of Mac.
const platform = { url, signature }
const manifest = {
  version,
  notes: `See https://github.com/esaiaswestberg/iridian/releases/tag/v${version}`,
  pub_date: new Date().toISOString(),
  platforms: { 'darwin-aarch64': platform, 'darwin-x86_64': platform },
}
console.log(JSON.stringify(manifest, null, 2))
