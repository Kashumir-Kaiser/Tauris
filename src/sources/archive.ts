import { Inflate } from 'fflate'
import { SaxesParser } from 'saxes'
import type { Input } from './files'

const MiB = 1 << 20
function valid(test: unknown): asserts test {
  if (!test) throw new Error('This book or deck is damaged, encrypted or too complex to read.')
}

// Read a conventional single-volume ZIP directory. Entries outside the book's
// spine and slide relationships stay on disk, including large embedded video.
async function archive(file: Input) {
  const tail = await file.get(Math.max(0, file.size - 65557), file.size)
  const view = new DataView(tail.buffer, tail.byteOffset, tail.byteLength)
  let at = tail.length - 22
  while (at >= 0 && view.getUint32(at, true) !== 0x06054b50) at--
  valid(at >= 0 && view.getUint32(at + 4, true) === 0)
  const total = view.getUint16(at + 10, true),
    length = view.getUint32(at + 12, true),
    start = view.getUint32(at + 16, true)
  valid(total <= 50000 && length <= 16 * MiB && start + length <= file.size)
  const directory = await file.get(start, start + length)
  const dv = new DataView(directory.buffer, directory.byteOffset, directory.byteLength)
  const files = new Map<string, { offset: number; packed: number; size: number; method: number }>()
  const decoder = new TextDecoder()
  for (let i = 0, p = 0; i < total; i++) {
    valid(dv.getUint32(p, true) === 0x02014b50 && (dv.getUint16(p + 8, true) & 1) === 0)
    const len = dv.getUint16(p + 28, true)
    const name = decoder.decode(directory.subarray(p + 46, p + 46 + len))
    valid(len <= 4096 && !files.has(name))
    files.set(name, {
      offset: dv.getUint32(p + 42, true),
      packed: dv.getUint32(p + 20, true),
      size: dv.getUint32(p + 24, true),
      method: dv.getUint16(p + 10, true)
    })
    p += 46 + len + dv.getUint16(p + 30, true) + dv.getUint16(p + 32, true)
  }

  // A short read-ahead window avoids one IPC request per adjacent XML part.
  let windowStart = 0,
    cache = new Uint8Array(0),
    remaining = 384 * MiB
  async function read(start: number, end: number) {
    if (start < windowStart || end > windowStart + cache.length) {
      cache = await file.get(start, Math.min(file.size, Math.max(start + 128 * 1024, end)))
      windowStart = start
    }
    return cache.subarray(start - windowStart, end - windowStart)
  }
  async function bytes(name: string, limit = 8 * MiB) {
    const entry = files.get(name)
    valid(entry && entry.size <= limit && entry.packed <= limit + MiB && (remaining -= entry.size) >= 0)
    const { offset, packed, size, method } = entry
    const header = await read(offset, offset + 30)
    const local = new DataView(header.buffer, header.byteOffset, header.byteLength)
    valid(local.getUint32(0, true) === 0x04034b50 && local.getUint16(8, true) === method)
    const first = offset + 30 + local.getUint16(26, true) + local.getUint16(28, true)
    valid(first + packed <= start)
    const data = await read(first, first + packed)
    if (method === 0) {
      valid(packed === size)
      return data
    }
    valid(method === 8)
    const out = new Uint8Array(size)
    let pos = 0
    const inflate = new Inflate((chunk) => {
      valid(pos + chunk.length <= size)
      out.set(chunk, pos)
      pos += chunk.length
    })
    for (let n = 0; n < packed; n += 8192) inflate.push(data.subarray(n, n + 8192), n + 8192 >= packed)
    valid(pos === size)
    return out
  }
  return {
    bytes,
    xml: async (name: string) => decoder.decode(await bytes(name)),
    has: (name: string) => files.has(name)
  }
}

type Part = Awaited<ReturnType<typeof archive>>
type Attributes = Record<string, string>
const local = (name: string) => name.split(':').pop()!
function parse(
  xml: string,
  open: (name: string, attrs: Attributes) => void,
  text?: (value: string) => void,
  close?: (name: string) => void
) {
  const parser = new SaxesParser()
  let depth = 0,
    elements = 0
  parser.on('opentag', (tag) => {
    valid(++depth <= 100 && ++elements <= 250000)
    open(local(tag.name), tag.attributes)
  })
  parser.on('closetag', (tag) => {
    depth--
    close?.(local(tag.name))
  })
  if (text) {
    parser.on('text', text)
    parser.on('cdata', text)
  }
  parser.write(xml).close()
}

// Resolve local archive keys only. No document URLs or HTML are opened.
function resolve(from: string, href: string) {
  valid(!!href && !/^(?:\w+:|\/\/)|\\/.test(href))
  const path = href.startsWith('/') ? [] : from.split('/').slice(0, -1)
  for (const part of decodeURIComponent(href.split('#')[0]).split('/')) {
    if (part === '..') valid(path.pop() !== undefined)
    else if (part && part !== '.') path.push(part)
  }
  return path.join('/')
}

async function relationships(zip: Part, part: string) {
  const path = part.replace(/([^/]+)$/, '_rels/$1.rels')
  const refs = new Map<string, string>()
  if (zip.has(path))
    parse(await zip.xml(path), (name, a) => {
      if (
        name === 'Relationship' &&
        a.TargetMode !== 'External' &&
        /\/(?:slide|notesSlide|image)$/.test(a.Type)
      )
        refs.set(a.Id, resolve(part, a.Target))
    })
  return refs
}

function slideText(xml: string) {
  const text: string[] = [],
    images: string[] = []
  let inText = false
  parse(
    xml,
    (tag, a) => {
      if (tag === 't') inText = true
      if (tag === 'br') text.push('\n')
      if (tag === 'blip' && a['r:embed']) images.push(a['r:embed'])
    },
    (s) => {
      if (inText) text.push(s)
    },
    (tag) => {
      if (tag === 't') inText = false
      if (tag === 'p') text.push('\n')
    }
  )
  return { text: text.join('').trim(), images }
}

export async function deck(file: Input) {
  const zip = await archive(file)
  const root = 'ppt/presentation.xml'
  const slides: string[] = []
  const refs = await relationships(zip, root)
  parse(await zip.xml(root), (tag, a) => {
    if (tag === 'sldId') {
      const slide = refs.get(a['r:id'])
      valid(slide)
      slides.push(slide)
    }
  })
  valid(slides.length > 0 && slides.length <= 25000)
  return {
    count: slides.length,
    async slide(page: number) {
      const path = slides[page - 1]
      if (!path) throw new Error('Slide not found.')
      const { text, images } = slideText(await zip.xml(path))
      const refs = await relationships(zip, path)
      const notesPath = [...refs.values()].find((name) => name.includes('/notesSlides/'))
      const notes = notesPath ? slideText(await zip.xml(notesPath)).text : ''
      const pictures = images
        .map((id) => refs.get(id))
        .filter((name): name is string => !!name && zip.has(name) && /\.(?:jpe?g|png|webp|gif)$/i.test(name))
      return {
        text,
        notes,
        count: pictures.length,
        async image(index: number) {
          const name = pictures[index - 1]
          if (!name) throw new Error('No matching embedded picture on this slide.')
          return zip.bytes(name, 32 * MiB)
        }
      }
    }
  }
}

export async function book(file: Input) {
  const zip = await archive(file)
  let root = ''
  parse(await zip.xml('META-INF/container.xml'), (name, a) => {
    if (name === 'rootfile' && !root) root = a['full-path']
  })
  valid(root)
  const manifest = new Map<string, string>(),
    order: string[] = []
  parse(await zip.xml(root), (name, a) => {
    if (name === 'item' && /^(?:application\/xhtml\+xml|text\/html)$/.test(a['media-type']))
      manifest.set(a.id, resolve(root, a.href))
    if (name === 'itemref') order.push(a.idref)
  })
  const chapters = order.map((id) => manifest.get(id)).filter((x): x is string => !!x)
  valid(chapters.length > 0 && chapters.length <= 25000)
  return {
    count: chapters.length,
    async chapter(index: number) {
      const chunks: string[] = []
      let inBody = false,
        skip = 0
      const hidden = (tag: string) => ['script', 'style', 'noscript', 'iframe'].includes(tag)
      const source = (await zip.xml(chapters[index - 1])).replaceAll('&nbsp;', '&#160;')
      parse(
        source,
        (tag) => {
          if (tag === 'body') inBody = true
          if (hidden(tag)) skip++
          if (tag === 'br') chunks.push('\n')
        },
        (s) => {
          if (inBody && !skip) chunks.push(s.replace(/\s+/g, ' '))
        },
        (tag) => {
          if (tag === 'body') inBody = false
          if (hidden(tag)) skip--
          if (/^(?:p|h[1-6]|li|div|section|tr)$/.test(tag)) chunks.push('\n')
        }
      )
      return chunks
        .join('')
        .replace(/ *\n[ \n]*/g, '\n')
        .trim()
    }
  }
}
