// Windows-only integration. Use real cmd.exe, Windows PowerShell and DPAPI in
// a disposable profile. The fixture never logs in, installs an app or deploys.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { randomBytes } from 'node:crypto'
import { mkdtempSync, rmSync, mkdirSync, copyFileSync, readFileSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

test(
  'Windows launcher starts from a path with spaces and DPAPI state survives reruns',
  { skip: process.platform !== 'win32' },
  (t) => {
    const dir = mkdtempSync(join(tmpdir(), 'Tauris setup & test '))
    t.after(() => rmSync(dir, { recursive: true, force: true, maxRetries: 4 }))
    const env = { ...process.env, LOCALAPPDATA: dir }
    for (const name of ['cloud', 'scripts']) mkdirSync(join(dir, name))
    const cmd = 'Setup Tauris Cloud.cmd'
    for (const file of [
      cmd,
      'scripts/cloud-state.ps1',
      'scripts/cloud-bootstrap.ps1',
      'scripts/cloud-desktop.ps1'
    ]) {
      copyFileSync(file, join(dir, file))
    }
    writeFileSync(join(dir, 'cloud/package.json'), '{"name":"fixture","version":"1.0.0"}')
    writeFileSync(
      join(dir, 'cloud/package-lock.json'),
      '{"lockfileVersion":3,"packages":{"":{"name":"fixture","version":"1.0.0"}}}'
    )
    writeFileSync(join(dir, 'scripts/setup-cloud.mjs'), "console.log('Tauris test entry reached')")
    writeFileSync(join(dir, 'launcher.cmd'), '@call "Setup Tauris Cloud.cmd"\r\n')
    const start = spawnSync(process.env.ComSpec, ['/d', '/c', 'launcher.cmd'], {
      cwd: dir,
      env,
      input: '\r\n',
      encoding: 'utf8',
      timeout: 90000
    })
    assert.equal(start.status, 0, start.stdout + start.stderr)
    assert.match(start.stdout, /Tauris test entry reached/)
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
  'the setup dialog enforces account selection and masks the short-lived code',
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
    $url = 'https://test.example.workers.dev/mcp'
    $secret = 'tc-' + 'a' * 24
    $window = New-SetupWindow @{url=$url;code=$secret}
    if ($window.Controls['Server'].Text -cne $url) { throw 'Wrong URL' }
    if (!$window.Controls['Code'].UseSystemPasswordChar -or $window.Controls['Code'].Text -cne $secret) { throw 'Wrong code field' }
    $window.Dispose()
    Write-Output 'Dialog ready'
  `
    )
    assert.match(output, /Dialog ready/)
    assert.doesNotMatch(output, /tc-a/)
  }
)

test(
  'Windows pairing requires a cloud-only capable app and preserves a matching v1 DPAPI token',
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
    [IO.File]::WriteAllText($appPath, 'tauris-cloud-independent-v2')
    . .\scripts\cloud-desktop.ps1 -Phase Prepare
    [IO.File]::WriteAllText($appPath, $legacyProtocol)
    if (Test-Compatible $appPath) { throw 'v1 still enables local MCP' }
    Add-Type -AssemblyName System.Security
    $request = [Console]::In.ReadToEnd()
    $old = $request | ConvertFrom-Json
    $old | Add-Member -NotePropertyName protocol -NotePropertyValue $legacyProtocol
    $raw = [Text.Encoding]::UTF8.GetBytes(($old | ConvertTo-Json -Compress))
    $blob = [Security.Cryptography.ProtectedData]::Protect($raw, $null, [Security.Cryptography.DataProtectionScope]::CurrentUser)
    [void][IO.Directory]::CreateDirectory($state)
    [IO.File]::WriteAllBytes($pairing, $blob)
    [Console]::SetIn([IO.StringReader]::new($request))
    Save-Pairing
    if ([Convert]::ToBase64String([IO.File]::ReadAllBytes($pairing)) -cne [Convert]::ToBase64String($blob)) {
        throw 'Changed the existing pairing'
    }
    Write-Output 'Existing pairing retained'
  `,
      JSON.stringify({ token, url })
    )
    assert.match(output, /Existing pairing retained/)
    assert.ok(!output.includes(token))
  }
)
