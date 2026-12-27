import { defineConfig } from '@playwright/test'
import { mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
// Each process owns only the directory it created. Playwright stops the host before exit.
const dataDir = mkdtempSync(join(tmpdir(), 'tauris-test-'))
process.once('exit', () => {
  try {
    rmSync(dataDir, { recursive: true, force: true, maxRetries: 3 })
  } catch {
    console.warn('Could not remove the temporary browser workspace at ' + dataDir)
  }
})
const port = process.env.TAURIS_TEST_PORT || '3298'
const baseURL = 'http://127.0.0.1:' + port
export default defineConfig({
  testDir: 'tests/e2e',
  workers: 1,
  timeout: 60_000,
  use: { baseURL, launchOptions: { executablePath: process.env.CHROMIUM_PATH }, trace: 'retain-on-failure' },
  webServer: {
    command: 'cargo run --locked --no-default-features --manifest-path src-tauri/Cargo.toml --bin tauris-web',
    url: baseURL,
    timeout: 240_000,
    env: {
      TAURIS_DIST: join(process.cwd(), 'dist'),
      // Never pair the disposable test workspace with a developer's live Worker.
      TAURIS_CLOUD_URL: '',
      TAURIS_CLOUD_TOKEN: '',
      TAURIS_CLOUD_WORKSPACE: '',
      TAURIS_BACKUP_DIR: '',
      TAURIS_DATA_DIR: dataDir,
      TAURIS_PORT: port
    }
  }
})
