import { defineConfig } from '@playwright/test'
import { mkdtempSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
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
      TAURIS_BACKUP_DIR: '',
      TAURIS_DATA_DIR: mkdtempSync(join(tmpdir(), 'tauris-test-')),
      TAURIS_PORT: port
    }
  }
})
