import { test } from 'node:test'
import assert from 'node:assert/strict'
import { mkdirSync, mkdtempSync, readFileSync, rmSync, utimesSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { cachedTools, cargoBin, publishInstaller, target } from './build-windows.mjs'

const root = fileURLToPath(new URL('../', import.meta.url))
const contents = (path) => readFileSync(join(root, path), 'utf8')
const json = (path) => JSON.parse(contents(path))
const version = json('package.json').version

function temporary(t) {
  const dir = mkdtempSync(join(tmpdir(), 'Tauris build with spaces '))
  t.after(() => rmSync(dir, { recursive: true, force: true }))
  return dir
}

function write(path, contents) {
  mkdirSync(dirname(path), { recursive: true })
  writeFileSync(path, contents)
}

test('rustup fallback prefers a complete custom Cargo home, then the Windows profile', () => {
  const env = { USERPROFILE: 'C:\\Users\\Ada L', CARGO_HOME: 'D:\\Rust SDK' }
  const files = new Set()
  const exists = (file) => files.has(file)
  assert.equal(cargoBin(env, exists), undefined)
  files.add('D:\\Rust SDK\\bin\\cargo.exe')
  files.add('C:\\Users\\Ada L\\.cargo\\bin\\cargo.exe')
  files.add('C:\\Users\\Ada L\\.cargo\\bin\\rustc.exe')
  assert.equal(cargoBin(env, exists), 'C:\\Users\\Ada L\\.cargo\\bin')
  files.add('D:\\Rust SDK\\bin\\rustc.exe')
  assert.equal(cargoBin(env, exists), 'D:\\Rust SDK\\bin')
})

test('cached dependencies need the same lock key and Windows native bindings', (t) => {
  const dir = temporary(t)
  const installed = (key) => cachedTools(dir, key, 'x64')
  assert.equal(installed('a'), false)
  const modules = join(dir, 'node_modules')
  write(join(modules, '.tauris-deps'), 'a\r\n')
  for (const file of [
    '.bin/vite.cmd',
    '@tauri-apps/cli/tauri.js',
    '@tauri-apps/cli-win32-x64-msvc/package.json'
  ]) {
    write(join(modules, file), '')
  }
  assert.equal(installed('a'), false)
  write(join(modules, '@rolldown/binding-win32-x64-msvc/package.json'), '')
  assert.equal(installed('a'), true)
  assert.equal(installed('b'), false)
})

function pe(machine) {
  const header = Buffer.alloc(128)
  header.writeUInt16LE(0x5a4d, 0)
  header.writeUInt32LE(64, 60)
  header.writeUInt32LE(0x4550, 64)
  header.writeUInt16LE(machine, 68)
  return header
}

test('publication requires a fresh installer and all x64 binaries and preserves a prior good build on failure', (t) => {
  const dir = temporary(t)
  const build = join(dir, 'target', target, 'release')
  const installer = join(build, 'bundle', 'nsis', 'Tauris_' + version + '_x64-setup.exe')
  const release = join(dir, 'release')
  const output = join(release, 'Tauris-Setup-x64.exe')
  const started = Date.now()
  const publish = () => publishInstaller(build, release, version, started)
  write(output, 'previous')
  write(installer, pe(0x14c))
  utimesSync(installer, 100, 100)
  assert.throws(publish, /No new NSIS installer/)
  write(installer, pe(0x14c))
  for (const bin of ['tauris.exe', 'tauris-web.exe']) write(join(build, bin), pe(0x8664))
  assert.throws(publish, /tauris-mcp.exe/)
  const mcp = join(build, 'tauris-mcp.exe')
  write(mcp, pe(0x14c))
  assert.throws(publish, /architecture/)
  write(mcp, 'corrupt')
  assert.throws(publish, /Invalid Windows executable/)
  assert.equal(readFileSync(output, 'utf8'), 'previous')
  write(mcp, pe(0x8664))
  assert.equal(publish(), output)
  assert.deepEqual(readFileSync(output), pe(0x14c))
})

test('the locked Tauri CLI supports current-user NSIS and the configured WebView2 bootstrapper', () => {
  const defs = json('node_modules/@tauri-apps/cli/config.schema.json').definitions
  const { targets, windows } = json('src-tauri/tauri.windows.conf.json').bundle
  assert.deepEqual(targets, ['nsis'])
  for (const key of Object.keys(windows)) assert.ok(key in defs.WindowsConfig.properties, key)
  for (const key of Object.keys(windows.nsis)) assert.ok(key in defs.NsisConfig.properties, key)
  assert.ok(defs.NSISInstallerMode.oneOf.some((item) => item.enum.includes(windows.nsis.installMode)))
  assert.equal(windows.nsis.installMode, 'currentUser')
  assert.ok(
    defs.WebviewInstallMode.oneOf.some((item) =>
      item.properties.type.enum.includes(windows.webviewInstallMode.type)
    )
  )
  assert.equal(windows.webviewInstallMode.type, 'downloadBootstrapper')
  const icon = readFileSync(join(root, 'src-tauri', windows.nsis.installerIcon))
  assert.equal(icon.readUInt16LE(2), 1)
  const sizes = Array.from({ length: icon.readUInt16LE(4) }, (_, i) => icon[6 + 16 * i] || 256)
  for (const size of [16, 24, 32, 48, 64, 256]) assert.ok(sizes.includes(size))
})

test('the main application, companion binaries and web assets share one package version', () => {
  const cargo = contents('src-tauri/Cargo.toml')
  const cargoLock = contents('src-tauri/Cargo.lock')
  const lock = json('package-lock.json')
  assert.equal(lock.version, version)
  assert.equal(lock.packages[''].version, version)
  assert.equal(json('src-tauri/tauri.conf.json').version, version)
  for (const file of [cargo, cargoLock])
    assert.ok(file.replaceAll('\r\n', '\n').includes('name = "tauris"\nversion = "' + version + '"'))
  for (const bin of ['tauris', 'tauris-mcp', 'tauris-web'])
    assert.ok(cargo.replaceAll('\r\n', '\n').includes('[[bin]]\nname = "' + bin + '"'))
  assert.equal(json('src-tauri/resources.json').bundle.resources['../dist/'], 'dist/')
})

test('tunnel archives must match the pinned release before extraction', async () => {
  const { unpackRuntime } = await import('./tunnel-runtime.mjs')
  assert.throws(() => unpackRuntime(Buffer.from('untrusted archive')), /checksum mismatch/)
})
