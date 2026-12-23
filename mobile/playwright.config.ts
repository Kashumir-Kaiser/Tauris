import { defineConfig } from '@playwright/test'
export default defineConfig({
  testDir: './tests',
  outputDir: '../test-results/phone',
  workers: 1,
  timeout: 60000,
  expect: { timeout: 10000 },
  use: {
    baseURL: 'https://appassets.androidplatform.net',
    viewport: { width: 390, height: 844 },
    hasTouch: true,
    isMobile: true,
    launchOptions: { executablePath: process.env.CHROMIUM_PATH }
  }
})
