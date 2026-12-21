import { defineConfig, type Plugin } from 'vite'
import { svelte } from '@sveltejs/vite-plugin-svelte'
import { readdirSync, readFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { gzipSync } from 'node:zlib'

// The local host can serve the first paint without a script round trip or
// runtime compression. Tauri uses the same assets directly from its bundle.
function startupAssets(): Plugin {
  return {
    name: 'tauris-startup',
    apply: 'build',
    transformIndexHtml: {
      order: 'post',
      handler(html) {
        const script = readFileSync('public/appearance.js', 'utf8').replaceAll('\r\n', '\n')
        return html.replace('<script src="/appearance.js"></script>', () => '<script>' + script + '</script>')
      }
    },
    generateBundle: {
      order: 'post',
      handler(_, output) {
        const entry = output['index.html']
        if (entry?.type !== 'asset') return
        for (const [, name] of String(entry.source).matchAll(
          /(?:href|src)="\/(assets\/[^"]+\.(?:css|js))"/g
        )) {
          const file = output[name]
          if (!file) continue
          const bytes = file.type === 'asset' ? file.source : file.code
          if (bytes.length >= 1024) {
            this.emitFile({ type: 'asset', fileName: name + '.gz', source: gzipSync(bytes) })
          }
        }
      }
    }
  }
}

// The PDF reader and OCR worker resolve these files by name. Keep an explicit
// allowlist for development and emit the same local assets in packaged builds.
function readingAssets(): Plugin {
  const assets = new Map<string, string>()
  function add(name: string, path: string) {
    assets.set('reader/' + name, resolve('node_modules', path))
  }
  for (const folder of ['cmaps', 'standard_fonts', 'wasm', 'iccs']) {
    const dir = 'pdfjs-dist/' + folder
    for (const file of readdirSync(resolve('node_modules', dir))) {
      if (!file.startsWith('quickjs')) add(folder + '/' + file, dir + '/' + file)
    }
  }
  add('eng.traineddata.gz', '@tesseract.js-data/eng/4.0.0_best_int/eng.traineddata.gz')
  add('ocr.js', 'tesseract.js/dist/worker.min.js')
  add('ocr-core.js', 'tesseract.js-core/tesseract-core-lstm.wasm.js')
  add('pdf.worker.mjs', 'pdfjs-dist/legacy/build/pdf.worker.min.mjs')
  add('LICENSE-PDFJS.txt', 'pdfjs-dist/LICENSE')
  add('LICENSE-TESSERACT.txt', 'tesseract.js/LICENSE.md')
  add('LICENSE-OCR-CORE.txt', 'tesseract.js-core/LICENSE')
  add('worker.min.js.LICENSE.txt', 'tesseract.js/dist/worker.min.js.LICENSE.txt')
  return {
    name: 'tauris-local-reader',
    configureServer(server) {
      server.middlewares.use((req, res, next) => {
        const name = req.url?.slice(1).split('?')[0] ?? ''
        const file = assets.get(name)
        if (!file) return next()
        res.setHeader(
          'Content-Type',
          /\.m?js$/.test(name)
            ? 'text/javascript'
            : name.endsWith('.wasm')
              ? 'application/wasm'
              : 'application/octet-stream'
        )
        res.end(readFileSync(file))
      })
    },
    generateBundle() {
      for (const [fileName, path] of assets)
        this.emitFile({ type: 'asset', fileName, source: readFileSync(path) })
    }
  }
}

export default defineConfig({
  plugins: [svelte(), readingAssets(), startupAssets()],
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
