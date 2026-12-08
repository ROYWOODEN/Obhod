import { readFileSync, writeFileSync } from 'node:fs'

const [version, ...extra] = process.argv.slice(2)
const releaseVersion = /^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(-beta\.[1-9][0-9]*)?$/

if (!version || extra.length || !releaseVersion.test(version)) {
  console.error('Usage: pnpm version:set <version> (e.g. 0.1.0-beta.2 or 0.1.0)')
  process.exit(1)
}

const jsonVersion = /^(\s*"version":\s*")[^"\r\n]+(")/gm
const cargoVersion = /^(name = "obhod"\r?\nversion = ")[^"\r\n]+(")/gm
const manifests = [
  ['package.json', jsonVersion],
  ['src-tauri/tauri.conf.json', jsonVersion],
  ['src-tauri/Cargo.toml', cargoVersion],
  ['src-tauri/Cargo.lock', cargoVersion],
]

const updates = manifests.map(([path, pattern]) => {
  const file = new URL(`../${path}`, import.meta.url)
  const contents = readFileSync(file, 'utf8')
  if ([...contents.matchAll(pattern)].length !== 1) {
    throw new Error(`Expected exactly one version entry in ${path}`)
  }
  return [file, contents, contents.replace(pattern, (_, before, after) => before + version + after)]
})

for (const [file, original, updated] of updates) {
  if (original !== updated) writeFileSync(file, updated)
}

console.log(`Obhod version set to ${version}`)
