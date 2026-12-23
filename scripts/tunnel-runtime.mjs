// Windows packaging only. Never download or update executables at app startup.
import { createHash } from 'node:crypto'
import { execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { unzipSync } from 'fflate'

const { version, archiveSha256, exeSha256 } = JSON.parse(
  readFileSync(new URL('../src-tauri/tunnel-runtime.json', import.meta.url))
)
const stem = `tunnel-client-runtime-${version}-windows-amd64`
const url = `https://github.com/openai/tunnel-client/releases/download/${version}/${stem}.zip`
const sha256 = (bytes) => createHash('sha256').update(bytes).digest('hex')
const binary = 'tunnel-client-runtime.exe'

export function unpackRuntime(bytes) {
  if (sha256(bytes) !== archiveSha256) throw Error('OpenAI tunnel archive checksum mismatch.')
  const zip = unzipSync(bytes)
  if (!zip[binary] || sha256(zip[binary]) !== exeSha256)
    throw Error('OpenAI tunnel executable checksum mismatch.')
  return {
    [binary]: zip[binary],
    LICENSE: zip.LICENSE,
    NOTICE: zip.NOTICE,
    'licenses.txt': zip[stem + '-licenses.txt'],
    'runtime.spdx.json': zip[stem + '.spdx.json']
  }
}

export function prepareRuntime(root, resources) {
  const target = join(root, 'src-tauri', 'target')
  const folder = join(target, 'tunnel')
  mkdirSync(folder, { recursive: true })
  const cache = join(target, stem + '.zip')
  let bytes = existsSync(cache) && readFileSync(cache)
  if (!bytes || sha256(bytes) !== archiveSha256) {
    console.log('Fetching the pinned OpenAI tunnel runtime ' + version)
    bytes = execFileSync(
      'curl.exe',
      [
        '--disable',
        '--fail',
        '--location',
        '--proto',
        '=https',
        '--retry',
        '3',
        '--max-time',
        '180',
        '--silent',
        '--show-error',
        url
      ],
      { maxBuffer: 32 * 1024 * 1024 }
    )
  }
  const files = unpackRuntime(bytes)
  writeFileSync(cache, bytes)
  for (const [name, data] of Object.entries(files)) {
    if (!data?.length) throw Error('Missing tunnel runtime file ' + name)
    writeFileSync(join(folder, name), data)
    resources['target/tunnel/' + name] = 'tunnel/' + name
  }
}
