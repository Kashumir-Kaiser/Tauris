import { defineConfig } from 'vite'
import { svelte } from '@sveltejs/vite-plugin-svelte'

// Separate entry point. The APK never bundles desktop commands, OCR or the editors.
export default defineConfig({
  root: 'mobile',
  base: './',
  publicDir: false,
  plugins: [svelte()],
  build: {
    outDir: '../dist-mobile',
    emptyOutDir: true,
    target: 'chrome105'
  }
})
