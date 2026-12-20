import { book, deck } from './archive'
import type { Input, Passage } from './files'

// The worker parses local XML without a DOM, network access or a database
// handle. Wait for each read and write before asking for more.
let receive: (value: Uint8Array<ArrayBuffer>) => void
function request(data: object) {
  return new Promise<Uint8Array<ArrayBuffer>>((resolve) => {
    receive = resolve
    postMessage(data)
  })
}

async function run(format: string, size: number) {
  const input: Input = { size, get: (start, end) => request({ start, end }) }
  let batch: Passage[] = []
  let length = 0
  async function add(p: Passage) {
    batch.push(p)
    length += p.text.length
    if (length >= 192 * 1024 || batch.length >= 24) {
      await request({ batch })
      batch = []
      length = 0
    }
  }
  if (format === 'epub') {
    const epub = await book(input)
    let page = 0
    for (let i = 1; i <= epub.count; i++) {
      const text = await epub.chapter(i)
      // Keep ordinary chapters whole and split only oversized chapters.
      let pos = 0
      do {
        const remaining = text.length - pos
        let end = pos + Math.min(remaining, 64000)
        if (end < text.length && /[\uD800-\uDBFF]/.test(text[end - 1])) end--
        await add({
          page: ++page,
          locator: (page !== i || text.length > 64000 ? 'Section ' + page + ' · ' : '') + 'Chapter ' + i,
          text: text.slice(pos, end)
        })
        pos = end
      } while (pos < text.length)
    }
  } else {
    const slides = await deck(input)
    for (let page = 1; page <= slides.count; page++) {
      const slide = await slides.slide(page)
      const parts = [slide.text]
      if (slide.notes) parts.push('Speaker notes\n' + slide.notes)
      if (slide.count) parts.push('Embedded pictures · ' + slide.count)
      await add({ page, locator: 'Slide ' + page, text: parts.filter(Boolean).join('\n\n') })
    }
  }
  postMessage({ batch, done: true })
}

self.onmessage = ({ data }) => {
  if (data.format) void run(data.format, data.size).catch((e) => postMessage({ error: String(e) }))
  else receive(data.bytes)
}
