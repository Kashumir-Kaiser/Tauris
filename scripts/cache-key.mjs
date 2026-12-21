// Hash names and contents so edits, renames and deletions invalidate the build.
import { createHash } from 'node:crypto'
import { readFileSync, readdirSync, statSync } from 'node:fs'
import { join } from 'node:path'

const hash = createHash('sha256')
function include(path) {
  const stat = statSync(path, { throwIfNoEntry: false })
  if (stat?.isDirectory()) {
    for (const child of readdirSync(path).sort()) include(join(path, child))
  } else if (stat?.isFile()) {
    hash.update(JSON.stringify([path, stat.size])).update(readFileSync(path))
  }
}

hash.update(JSON.stringify([process.platform, process.arch, process.versions.node]))
const prefix = process.argv[2] === 'audit' ? 'scripts/audit/' : ''
include(prefix + 'package.json')
include(prefix + 'package-lock.json')

if (process.argv[2] === 'web') {
  for (const path of [
    'src',
    'public',
    'index.html',
    'vite.config.ts',
    'svelte.config.js',
    'tsconfig.json',
    '.env',
    '.env.local',
    '.env.production',
    '.env.production.local',
    'dist'
  ])
    include(path)
  for (const key of Object.keys(process.env)
    .filter((k) => k.startsWith('VITE_') || k === 'NODE_ENV')
    .sort())
    hash.update(JSON.stringify([key, process.env[key]]))
}
console.log(hash.digest('hex'))
