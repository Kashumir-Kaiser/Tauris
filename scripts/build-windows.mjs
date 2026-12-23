// Used by Build Tauris.cmd and npm run package:windows. Never run on app startup.
import { spawnSync } from 'node:child_process'
import {
  closeSync,
  copyFileSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  openSync,
  readFileSync,
  readSync,
  realpathSync,
  renameSync,
  rmSync,
  statSync,
  writeFileSync
} from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join, win32 } from 'node:path'
import { fileURLToPath } from 'node:url'

const script = fileURLToPath(import.meta.url)
const project = dirname(dirname(script))
export const target = 'x86_64-pc-windows-msvc'
const stable = 'stable-' + target
const output = 'Tauris-Setup-x64.exe'
const rustHelp =
  'Install stable x64 MSVC Rust from https://rustup.rs/ or run rustup toolchain install ' + stable
const compilerHelp =
  'In Visual Studio Installer, install Desktop development with C++, MSVC x64/x86 tools and a Windows 10 or 11 SDK.'

// Explorer may still have the PATH from before rustup was installed.
// Do not modify the user's shell profile or global Rust default.
export function cargoBin(env, exists = existsSync) {
  const candidates = [
    env.CARGO_HOME,
    env.USERPROFILE && win32.join(env.USERPROFILE, '.cargo'),
    env.HOME && win32.join(env.HOME, '.cargo')
  ]
  return candidates
    .filter(Boolean)
    .map((home) => win32.join(home, 'bin'))
    .find((bin) => exists(win32.join(bin, 'cargo.exe')) && exists(win32.join(bin, 'rustc.exe')))
}

function run(command, args, hint, capture = false) {
  const result = spawnSync(command, args, {
    cwd: project,
    encoding: 'utf8',
    stdio: ['ignore', capture ? 'pipe' : 'inherit', 'inherit']
  })
  if (result.error || result.status !== 0) {
    throw new Error([result.error?.message, hint].filter(Boolean).join('\n'))
  }
  return result.stdout?.trim()
}

function checkCompiler() {
  const cargo = cargoBin(process.env)
  process.env.PATH = [cargo, dirname(process.execPath), process.env.PATH].filter(Boolean).join(';')
  const compiler = () => spawnSync('rustc.exe', ['-vV'], { encoding: 'utf8' }).stdout ?? ''
  if (!compiler().includes('host: ' + target)) {
    process.env.RUSTUP_TOOLCHAIN = stable
    if (!compiler().includes('host: ' + target)) throw new Error(rustHelp)
  }
  run('cargo.exe', ['--version'], rustHelp)
  // Explorer can launch without cl.exe and link.exe on PATH. Let rustc
  // locate Visual Studio and exercise the SDK linker before downloading npm packages.
  const temp = mkdtempSync(join(tmpdir(), 'tauris-toolcheck-'))
  try {
    const source = join(temp, 'check.rs')
    writeFileSync(source, 'fn main() {}')
    run('rustc.exe', ['--target', target, '--out-dir', temp, source], compilerHelp)
  } finally {
    rmSync(temp, { recursive: true, force: true, maxRetries: 3 })
  }
}

export function cachedTools(root, key, arch = process.arch) {
  const node = join(root, 'node_modules')
  const cache = join(node, '.tauris-deps')
  return (
    existsSync(cache) &&
    readFileSync(cache, 'utf8').trim() === key &&
    [
      '.bin/vite.cmd',
      '@tauri-apps/cli/tauri.js',
      '@tauri-apps/cli-win32-' + arch + '-msvc/package.json',
      '@rolldown/binding-win32-' + arch + '-msvc/package.json'
    ].every((file) => existsSync(join(node, file)))
  )
}

function installDependencies() {
  const key = run(process.execPath, ['scripts/cache-key.mjs'], 'Could not check the npm lockfile.', true)
  if (cachedTools(project, key)) {
    console.log('Reusing the locked Node dependencies.')
    return
  }
  console.log('Installing locked dependencies...')
  const npm = join(dirname(process.execPath), 'node_modules', 'npm', 'bin', 'npm-cli.js')
  const args = ['ci', '--include=dev', '--include=optional', '--prefer-offline', '--no-fund', '--no-audit']
  const hint = 'The locked npm install failed. Check the connection and that npm is installed with Node.js.'
  if (existsSync(npm)) run(process.execPath, [npm, ...args], hint)
  else run(process.env.ComSpec || 'cmd.exe', ['/d', '/c', 'npm.cmd', ...args], hint)
  writeFileSync(join(project, 'node_modules', '.tauris-deps'), key + '\n')
  if (!cachedTools(project, key))
    throw new Error(
      'The Windows Tauri or Vite build tools are missing. Install the x64 version of Node.js with npm and retry.'
    )
}

// The NSIS launcher itself can be x86. All installed app executables must be x64.
export function checkExecutable(file, installer = false) {
  const fd = openSync(file, 'r')
  try {
    const head = Buffer.alloc(64)
    if (
      readSync(fd, head, 0, 64, 0) !== 64 ||
      head.readUInt16LE() !== 0x5a4d ||
      readSync(fd, head, 0, 6, head.readUInt32LE(60)) !== 6 ||
      head.readUInt32LE() !== 0x4550
    ) {
      throw new Error('Invalid Windows executable: ' + file)
    }
    const machine = head.readUInt16LE(4)
    if (machine !== 0x8664 && !(installer && machine === 0x14c))
      throw new Error('Unexpected architecture: ' + file)
  } finally {
    closeSync(fd)
  }
}

export function publishInstaller(build, release, version, started) {
  const installer = join(build, 'bundle', 'nsis', 'Tauris_' + version + '_x64-setup.exe')
  if (!existsSync(installer) || statSync(installer).mtimeMs < started - 2000)
    throw new Error('No new NSIS installer found at ' + installer)
  checkExecutable(installer, true)
  for (const name of ['tauris.exe', 'tauris-mcp.exe', 'tauris-web.exe']) checkExecutable(join(build, name))
  mkdirSync(release, { recursive: true })
  const staged = mkdtempSync(join(release, '.tauris-build-'))
  const file = join(release, output)
  try {
    copyFileSync(installer, join(staged, output))
    renameSync(join(staged, output), file)
  } finally {
    rmSync(staged, { recursive: true, force: true, maxRetries: 3 })
  }
  return file
}

async function build() {
  if (process.platform !== 'win32') throw new Error('Run this Windows build on Windows with MSVC.')
  const [major, minor] = process.versions.node.split('.').map(Number)
  if (major < 22 || (major === 22 && minor < 12)) throw new Error('Install Node.js 24 LTS or newer with npm.')
  console.log('Checking the Windows x64 toolchain...')
  checkCompiler()
  const metadata = JSON.parse(
    run(
      'cargo.exe',
      [
        'metadata',
        '--locked',
        '--no-deps',
        '--format-version',
        '1',
        '--manifest-path',
        'src-tauri/Cargo.toml'
      ],
      'Open the extracted project folder and check Cargo.toml and Cargo.lock.',
      true
    )
  )
  const version = metadata.packages.find((p) => p.name === 'tauris').version
  // Tauri launches Cargo from src-tauri, so preserve even a relative target override.
  process.env.CARGO_TARGET_DIR = metadata.target_directory
  const buildDir = join(metadata.target_directory, target, 'release')
  installDependencies()
  const config = JSON.parse(readFileSync(join(project, 'src-tauri', 'resources.json')))
  const { prepareRuntime } = await import('./tunnel-runtime.mjs')
  prepareRuntime(project, config.bundle.resources)
  checkExecutable(join(project, 'src-tauri', 'target', 'tunnel', 'tunnel-client-runtime.exe'))
  console.log('Building Tauris ' + version + ' for Windows x64. The first build may take several minutes.')
  const started = Date.now()
  run(
    process.execPath,
    [
      'node_modules/@tauri-apps/cli/tauri.js',
      'build',
      '--config',
      JSON.stringify(config),
      '--target',
      target,
      '--bundles',
      'nsis',
      '--',
      '--locked'
    ],
    'Windows packaging failed. Check the first error above. Close running build tools and verify network access for Cargo and NSIS.'
  )
  const path = publishInstaller(buildDir, join(project, 'release'), version, started)
  console.log('Installer saved to ' + path)
}

if (
  import.meta.main ??
  (process.argv[1] && realpathSync(process.argv[1]).toLowerCase() === realpathSync(script).toLowerCase())
) {
  try {
    await build()
  } catch (error) {
    console.error('\nTauris build failed. ' + error.message)
    process.exitCode = 1
  }
}
