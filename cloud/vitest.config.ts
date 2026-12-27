import { cloudflareTest, readD1Migrations } from '@cloudflare/vitest-plugin'
import { defineConfig } from 'vitest/config'

export default defineConfig({
  plugins: [
    cloudflareTest({
      wrangler: { configPath: './wrangler.example.jsonc' },
      miniflare: {
        bindings: {
          OWNER_SECRET: 'unit-test-owner-passphrase-0123456789',
          SYNC_SECRET: 'unit-test-desktop-credential-0123456789',
          MIGRATIONS: await readD1Migrations('./migrations')
        }
      }
    })
  ],
  test: { setupFiles: ['./test/setup.ts'] }
})
