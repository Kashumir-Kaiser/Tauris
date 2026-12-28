// Windows-only integration. Use real cmd.exe, Windows PowerShell and DPAPI in
// a disposable profile. The fixture never logs in, installs an app or deploys.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { spawn, spawnSync } from 'node:child_process'
import { once } from 'node:events'
import { createServer } from 'node:http'
import { createHmac, randomBytes } from 'node:crypto'
import {
  mkdtempSync,
  rmSync,
  mkdirSync,
  copyFileSync,
  readFileSync,
  readdirSync,
  writeFileSync
} from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

const updater = 'Update Tauris Cloud.cmd'
const archive = 'https://codeload.github.com/Kashumir-Kaiser/Tauris/zip/refs/heads/main'

test('standalone updater pins main and requires the saved user setup before downloading', () => {
  const batch = readFileSync(updater, 'utf8')
  assert.deepEqual(batch.match(/https?:\/\/[^']+/g), [archive])
  assert.match(batch, /-MaximumRedirection 0 .* -Uri 'https:/)
  assert.match(
    batch,
    /setup\.bin[\s\S]+Invoke-WebRequest[\s\S]+ExtractToDirectory[\s\S]+Setup Tauris Cloud\.cmd/
  )
  assert.ok(batch.length < 8191)
})

test(
  'one-file updater downloads in isolation, returns the child exit code and preserves setup.bin',
  { skip: process.platform !== 'win32' },
  async (t) => {
    const dir = mkdtempSync(join(tmpdir(), 'Tauris updater & test '))
    t.after(() => rmSync(dir, { recursive: true, force: true, maxRetries: 4 }))
    const cache = join(dir, 'TaurisCloud')
    const source = join(dir, 'fixture', 'Tauris-main')
    const env = { ...process.env, LOCALAPPDATA: dir }
    mkdirSync(cache)
    mkdirSync(source, { recursive: true })
    writeFileSync(
      join(source, 'Setup Tauris Cloud.cmd'),
      '@echo Mock setup ran in the same console.\r\n@exit /b %MOCK_SETUP_EXIT%\r\n'
    )
    const zip = spawnSync(
      'powershell.exe',
      [
        '-NoProfile',
        '-NonInteractive',
        '-Command',
        "$ErrorActionPreference='Stop'; Add-Type -AssemblyName System.IO.Compression.FileSystem; " +
          "[IO.Compression.ZipFile]::CreateFromDirectory((Join-Path $env:LOCALAPPDATA 'fixture'),(Join-Path $env:LOCALAPPDATA 'main.zip'))"
      ],
      { env, encoding: 'utf8' }
    )
    assert.equal(zip.status, 0, zip.stderr)
    let payload = readFileSync(join(dir, 'main.zip'))
    let requests = 0
    const server = createServer((_request, response) => {
      requests++
      response.end(payload)
    })
    server.listen(0, '127.0.0.1')
    await once(server, 'listening')
    t.after(() => server.close())
    // Only the disposable test copy uses the local fixture service.
    const replacement = 'http://127.0.0.1:' + server.address().port + '/main.zip'
    const script = readFileSync(updater, 'utf8').replace(archive, replacement)
    assert.ok(script.includes(replacement) && !script.includes(archive))
    writeFileSync(join(dir, updater), script)
    writeFileSync(join(dir, 'launcher.cmd'), '@call "' + updater + '"\r\n')
    async function run(code, expected) {
      const child = spawn(process.env.ComSpec, ['/d', '/c', 'launcher.cmd'], {
        cwd: dir,
        env: { ...env, MOCK_SETUP_EXIT: String(code) },
        timeout: 30000
      })
      let output = ''
      for (const stream of [child.stdout, child.stderr])
        stream.on('data', (data) => {
          output += data
        })
      child.stdin.end('\r\n')
      const [status] = await once(child, 'close')
      assert.equal(status, expected, output)
      return output
    }
    assert.match(await run(0, 1), /No saved setup.bin/)
    assert.equal(requests, 0)
    const saved = randomBytes(48)
    writeFileSync(join(cache, 'setup.bin'), saved)
    for (const code of [0, 7]) {
      assert.match(await run(code, code), /Mock setup ran in the same console/)
      assert.deepEqual(readdirSync(cache), ['setup.bin'])
    }
    payload = Buffer.from('damaged archive')
    assert.doesNotMatch(await run(0, 1), /Mock setup ran/)
    assert.equal(requests, 3)
    assert.deepEqual(readdirSync(cache), ['setup.bin'])
    assert.deepEqual(readFileSync(join(cache, 'setup.bin')), saved)
  }
)

// Loaded only by the disposable launcher's copy of setup-cloud.mjs. Leave the
// entry point, PS process plumbing, code generation and DPAPI calls intact.
async function mockExternalServices() {
  const { default: child } = await import('node:child_process')
  const { syncBuiltinESMExports } = await import('node:module')
  const { writeFileSync, readFileSync } = await import('node:fs')
  const { default: assert } = await import('node:assert/strict')
  const recovery = process.env.EXPECT_RECOVERY === 'yes'
  const realSpawn = child.spawnSync
  const ok = (stdout = '') => ({ status: 0, stdout })
  child.spawnSync = (file, args, options) => {
    if (args.includes('scripts/cloud-state.ps1')) {
      if (recovery) assert.ok(args.includes('Load'))
      return realSpawn(file, args, options)
    }
    if (args.includes('node_modules/wrangler/bin/wrangler.js')) {
      if (args.includes('token')) return ok(JSON.stringify({ type: 'oauth', token: 'fake-wrangler-key' }))
      assert.ok(!recovery && ['d1', 'deploy', 'secret'].includes(args[1]))
      return ok()
    }
    if (args.includes('scripts/cloud-desktop.ps1')) {
      assert.ok(!recovery)
      return ok()
    }
    if (args.some((arg) => arg.includes('https://chatgpt.com/plugins'))) return ok()
    throw Error('Unexpected child process')
  }
  syncBuiltinESMExports()
  const account = 'a'.repeat(32)
  const database = 'aeafbc07-1530-45de-b66f-fe24c412ef15'
  const result = (value) => Response.json({ success: true, result: value })
  globalThis.fetch = async (url, init) => {
    const { hostname, origin, pathname } = new URL(url)
    if (hostname.endsWith('.workers.dev') && pathname === '/sync/catalog') {
      assert.equal(init.redirect, 'error')
      assert.equal(init.method, 'POST')
      assert.match(init.headers.Authorization, /^Bearer [a-f0-9]{64}$/)
      const tools = JSON.parse(readFileSync('cloud/src/desktop-tools.json', 'utf8')).map((t) => t.name)
      return Response.json({ tools: [...tools, 'list_operations'] })
    }
    if (hostname.endsWith('.workers.dev') && pathname === '/mcp') {
      return new Response(null, {
        status: 401,
        headers: {
          'www-authenticate':
            'Bearer resource_metadata="' + origin + '/.well-known/oauth-protected-resource/mcp"'
        }
      })
    }
    assert.equal(hostname, 'api.cloudflare.com')
    if (pathname === '/client/v4/accounts') return result([{ id: account }])
    const path = pathname.split(account)[1]
    if (path === '/d1/database/' + database + '/query') {
      const { sql, params } = JSON.parse(init.body)
      assert.match(sql, /INSERT OR REPLACE INTO pairing/)
      writeFileSync('verifier.txt', params[0], { flag: 'wx' })
      return result([{ success: true }])
    }
    assert.ok(!recovery)
    if (path.endsWith('/settings')) return Response.json({ errors: [{ code: 10007 }] }, { status: 404 })
    if (path === '/workers/subdomain') return result({ subdomain: 'fixture' })
    if (path === '/d1/database') return result(init.method === 'GET' ? [] : { uuid: database })
    if (path === '/storage/kv/namespaces') return result(init.method === 'GET' ? [] : { id: 'b'.repeat(32) })
    throw Error('Unexpected Cloudflare request')
  }
}

test(
  'both Windows launchers display the issued code in the original window and preserve DPAPI state',
  { skip: process.platform !== 'win32' },
  (t) => {
    const dir = mkdtempSync(join(tmpdir(), 'Tauris setup & test '))
    t.after(() => rmSync(dir, { recursive: true, force: true, maxRetries: 4 }))
    const env = { ...process.env, LOCALAPPDATA: dir }
    for (const name of ['cloud', 'cloud/src', 'scripts']) mkdirSync(join(dir, name))
    for (const file of [
      'Setup Tauris Cloud.cmd',
      'Get Tauris Code.cmd',
      'cloud/wrangler.example.jsonc',
      'cloud/src/desktop-tools.json',
      'scripts/cloud-state.ps1',
      'scripts/cloud-bootstrap.ps1',
      'scripts/cloud-hash.ps1',
      'scripts/cloud-desktop.ps1'
    ]) {
      copyFileSync(file, join(dir, file))
    }
    writeFileSync(join(dir, 'cloud/package.json'), '{"name":"fixture","version":"1.0.0"}')
    writeFileSync(
      join(dir, 'cloud/package-lock.json'),
      '{"lockfileVersion":3,"packages":{"":{"name":"fixture","version":"1.0.0"}}}'
    )
    const script = 'scripts/setup-cloud.mjs'
    writeFileSync(join(dir, script), "import './mock.mjs'\n" + readFileSync(script, 'utf8'))
    writeFileSync(join(dir, 'scripts/mock.mjs'), 'await (' + mockExternalServices.toString() + ')()')
    const run = (action, input = '') => {
      const p = spawnSync(
        'powershell.exe',
        [
          '-NoProfile',
          '-NonInteractive',
          '-ExecutionPolicy',
          'Bypass',
          '-File',
          'scripts/cloud-state.ps1',
          action
        ],
        { cwd: dir, env, input, encoding: 'utf8' }
      )
      assert.equal(p.status, 0, p.stderr)
      return p.stdout.trim()
    }
    assert.equal(run('Load'), '')
    let previous
    for (const cmd of ['Setup Tauris Cloud.cmd', 'Get Tauris Code.cmd']) {
      // Simulate the old launcher waiting on its hidden dialog. Its open
      // handle prevents an exclusive lock, but must not block code recovery.
      const lock = previous ? ' 9>>"TaurisCloud\\setup.lock"' : ''
      writeFileSync(join(dir, 'launcher.cmd'), '@call "' + cmd + '"' + lock + '\r\n')
      const start = spawnSync(process.env.ComSpec, ['/d', '/c', 'launcher.cmd'], {
        cwd: dir,
        env: { ...env, EXPECT_RECOVERY: previous ? 'yes' : 'no' },
        input: '\r\n',
        encoding: 'utf8',
        timeout: 90000
      })
      assert.equal(start.status, 0, start.stdout + start.stderr)
      const state = JSON.parse(run('Load'))
      assert.match(start.stdout, /ONE-TIME CODE/)
      assert.match(start.stdout, /Press any key to close this window/)
      const code = start.stdout.match(/^\s*(tc-[0-9a-f]{24})\s*$/m)?.[1]
      assert.ok(code, 'Missing one-time code in ' + cmd)
      assert.notEqual(code, previous)
      for (const secret of [state.token, state.owner, 'fake-wrangler-key']) {
        assert.ok(!(start.stdout + start.stderr).includes(secret))
      }
      const verifier = join(dir, 'verifier.txt')
      assert.equal(
        readFileSync(verifier, 'utf8'),
        createHmac('sha256', state.owner).update(code).digest('base64')
      )
      rmSync(verifier)
      previous = code
    }
    for (let n = 0; n < 2; n++) {
      const secret = randomBytes(32).toString('hex')
      const json = JSON.stringify({ token: secret })
      assert.equal(run('Save', json), '')
      assert.ok(!readFileSync(join(dir, 'TaurisCloud/setup.bin')).includes(secret))
      assert.equal(run('Load'), json)
    }
  }
)

function powershell(t, command, input = '') {
  const profile = mkdtempSync(join(tmpdir(), 'Tauris GUI & pairing '))
  t.after(() => rmSync(profile, { recursive: true, force: true, maxRetries: 4 }))
  const result = spawnSync(
    'powershell.exe',
    ['-NoProfile', '-STA', '-NonInteractive', '-ExecutionPolicy', 'Bypass', '-Command', command],
    { env: { ...process.env, LOCALAPPDATA: profile }, input, encoding: 'utf8', timeout: 30000 }
  )
  assert.equal(result.status, 0, result.stderr)
  return result.stdout
}

test(
  'the account selector requires an explicit choice',
  {
    skip: process.platform !== 'win32'
  },
  (t) => {
    const output = powershell(
      t,
      String.raw`
    $ErrorActionPreference = 'Stop'
    . .\scripts\cloud-connect.ps1
    $window = New-SetupWindow @{accounts=@(@{name='One';id='1'},@{name='Two';id='2'})}
    if ($window.AcceptButton.Enabled) { throw 'Implicit account selection' }
    $window.Controls['Account'].SelectedIndex = 1
    if (!$window.AcceptButton.Enabled) { throw 'Could not select account' }
    $window.Dispose()
    Write-Output 'Dialog ready'
  `
    )
    assert.match(output, /Dialog ready/)
  }
)

test(
  'Windows pairing requires the new app and upgrades only matching v1/v2/v3/v4 DPAPI credentials',
  {
    skip: process.platform !== 'win32'
  },
  (t) => {
    const token = randomBytes(32).toString('hex')
    const url = 'https://test.example.workers.dev'
    const output = powershell(
      t,
      String.raw`
    $ErrorActionPreference = 'Stop'
    $folder = Join-Path $env:LOCALAPPDATA 'Tauris'
    [void][IO.Directory]::CreateDirectory($folder)
    $appPath = Join-Path $folder 'tauris.exe'
    [IO.File]::WriteAllText($appPath, 'tauris-cloud-workspace-v5')
    . .\scripts\cloud-desktop.ps1 -Phase Prepare
    Add-Type -AssemblyName System.Security
    $request = [Console]::In.ReadToEnd()
    $scope = [Security.Cryptography.DataProtectionScope]::CurrentUser
    [void][IO.Directory]::CreateDirectory($state)
    foreach ($version in @($legacyProtocol, $independentProtocol, $toolsProtocol, $bulkProtocol, $protocol)) {
        [IO.File]::WriteAllText($appPath, $version)
        if ((Test-Compatible $appPath) -ne ($version -ceq $protocol)) { throw 'Wrong app eligibility' }
        $old = $request | ConvertFrom-Json
        $old | Add-Member -NotePropertyName protocol -NotePropertyValue $version
        $raw = [Text.Encoding]::UTF8.GetBytes(($old | ConvertTo-Json -Compress))
        $blob = [Security.Cryptography.ProtectedData]::Protect($raw, $null, $scope)
        [IO.File]::WriteAllBytes($pairing, $blob)
        [Console]::SetIn([IO.StringReader]::new($request.Replace('test.example','other.example')))
        try {
            Save-Pairing
            throw 'Accepted a different URL'
        } catch {
            if ($_.Exception.Message -notmatch 'pairing differs') { throw }
        }
        if ([Convert]::ToBase64String([IO.File]::ReadAllBytes($pairing)) -cne [Convert]::ToBase64String($blob)) {
            throw 'Replaced credentials on mismatch'
        }
        [Console]::SetIn([IO.StringReader]::new($request))
        Save-Pairing
        $stored = [IO.File]::ReadAllBytes($pairing)
        $plain = [Security.Cryptography.ProtectedData]::Unprotect($stored, $null, $scope)
        $new = [Text.Encoding]::UTF8.GetString($plain) | ConvertFrom-Json
        if ($new.url -cne $old.url -or $new.token -cne $old.token -or $new.protocol -cne $protocol) {
            throw 'Upgrade lost pairing'
        }
        if ($version -ceq $protocol -and [Convert]::ToBase64String($stored) -cne [Convert]::ToBase64String($blob)) {
            throw 'Rewrote a current pairing'
        }
    }
    Write-Output 'Existing pairing retained'
  `,
      JSON.stringify({ token, url })
    )
    assert.match(output, /Existing pairing retained/)
    assert.ok(!output.includes(token))
  }
)

test('Cloud setup never builds on the user PC and pins both downloads', () => {
  const helper = readFileSync('scripts/cloud-desktop.ps1', 'utf8')
  assert.doesNotMatch(helper, /Install-Compilers|cargo\.exe|rustup|winget|build-windows/i)
  const pin = JSON.parse(readFileSync('scripts/cloud-installer.json', 'utf8'))
  assert.equal(pin.version, JSON.parse(readFileSync('package.json', 'utf8')).version)
  for (const digest of [pin.exeSha256, pin.archiveSha256]) assert.match(digest, /^[0-9a-f]{64}$/)
  for (const id of [pin.run, pin.artifact]) assert.match(id, /^\d+$/)
})

test(
  'Windows stages the bundled installer and rejects a corrupt EXE or archive before execution',
  { skip: process.platform !== 'win32' },
  (t) => {
    const output = powershell(
      t,
      String.raw`
    $ErrorActionPreference = 'Stop'
    $folder = Join-Path $env:LOCALAPPDATA 'Tauris'
    [void][IO.Directory]::CreateDirectory($folder)
    [IO.File]::WriteAllText((Join-Path $folder 'tauris.exe'), 'tauris-cloud-workspace-v5')
    . .\scripts\cloud-desktop.ps1 -Phase Prepare
    $root = $env:LOCALAPPDATA
    $stage = Join-Path $root 'stage'
    $bundle = Join-Path $root 'release'
    $fixture = Join-Path $root 'fixture'
    foreach ($dir in $stage,$bundle,$fixture) { [void][IO.Directory]::CreateDirectory($dir) }
    $file = Join-Path $bundle 'Tauris-Setup-x64.exe'
    [IO.File]::WriteAllText($file,'test-payload')
    $archivePath = Join-Path $root 'fixture.zip'
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    [IO.Compression.ZipFile]::CreateFromDirectory($bundle,$archivePath)
    $info = @{version='1.2.3'; run='123'; artifact='234';
      archiveSha256=(Get-TaurisSHA256 $archivePath)
      exeSha256='6f06dd0e26608013eff30bb1e951cda7de3fdd9e78e907470e0dd5c0ed25e273'}
    $info | ConvertTo-Json | Set-Content (Join-Path $fixture 'cloud-installer.json')
    # Load the functions from a disposable copy, so the manifest lives in a test folder.
    $script = Join-Path $fixture 'cloud-desktop.ps1'
    Copy-Item .\scripts\cloud-hash.ps1 $fixture
    Copy-Item .\scripts\cloud-desktop.ps1 $script
    . $script -Phase Prepare
    function Invoke-WebRequest([switch]$UseBasicParsing,$Uri,$TimeoutSec,$OutFile) {
        if (Test-Path $file) { throw 'Unexpected network request' }
        Copy-Item -LiteralPath $archivePath -Destination $OutFile
    }
    foreach ($variant in 'bundled','download') {
        $staged = Get-Installer '1.2.3' $stage
        if ([IO.File]::ReadAllText($staged) -ne 'test-payload') { throw 'Missing payload' }
        Remove-Item $staged
        if ($variant -eq 'bundled') { [IO.File]::WriteAllText($file,'wrong') }
        else { [IO.File]::WriteAllText($archivePath,'wrong') }
        try {
            Get-Installer '1.2.3' $stage
            throw 'Accepted a changed file'
        } catch { if ($_.Exception.Message -notmatch 'checksum mismatch') { throw } }
        Remove-Item $file -Force -ErrorAction SilentlyContinue
        Get-ChildItem -LiteralPath $stage | Remove-Item
    }
    Write-Host 'Both checksum checks passed'
    `
    )
    assert.match(output, /Both checksum checks passed/)
  }
)
