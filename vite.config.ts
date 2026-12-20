import { defineConfig } from 'vite'
import { svelte } from '@sveltejs/vite-plugin-svelte'

export default defineConfig({
  plugins: [svelte()],
  server: { host: '127.0.0.1', port: 1420, strictPort: true },
  build: {
    target: ['es2022', 'safari16'],
    rolldownOptions: {
      output: {
        codeSplitting: { groups: [{ name: 'prosemirror', test: /node_modules[\\/]prosemirror-/ }] }
      }
    }
  },
  clearScreen: false
})
