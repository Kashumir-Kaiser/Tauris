import { defineConfig } from '@playwright/test'
const port=process.env.TAURIS_PHONE_TEST_PORT || '4376'
const baseURL='http://127.0.0.1:'+port
export default defineConfig({
  testDir: './tests',
  outputDir: '../test-results/phone',
  workers:1, timeout:60000,
  use:{baseURL, viewport:{width:390,height:844},hasTouch:true,isMobile:true,
    launchOptions:{executablePath:process.env.CHROMIUM_PATH}},
  webServer:{command:'node node_modules/vite/bin/vite.js preview --config vite.mobile.config.ts --port '+port+' --host 127.0.0.1 --strictPort',
    cwd:process.cwd(),url:baseURL,timeout:60000}
})
