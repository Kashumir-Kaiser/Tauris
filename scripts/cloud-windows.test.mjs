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
