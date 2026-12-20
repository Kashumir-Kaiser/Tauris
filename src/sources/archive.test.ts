import { describe, expect, it } from 'vitest'
import { strToU8, zipSync } from 'fflate'
import { book, deck } from './archive'
import { pageFor } from './files'

function packed(files: Record<string, string | Uint8Array>) {
  const data = zipSync(
    Object.fromEntries(
      Object.entries(files).map(([name, value]) => [name, typeof value === 'string' ? strToU8(value) : value])
    ),
    { level: 0 }
  )
  const reads: number[] = []
  return {
    reads,
    size: data.byteLength,
    async get(a: number, b: number) {
      reads.push(b - a)
      return data.slice(a, b)
    }
  }
}

describe('local library archives', () => {
  it('indexes EPUBs in reading order, excluding metadata, styles and scripts', async () => {
    const input = packed({
      'META-INF/container.xml':
        '<container><rootfiles><rootfile full-path="OEBPS/book.opf"/></rootfiles></container>',
      'OEBPS/book.opf':
        '<package><manifest><item id="a" media-type="application/xhtml+xml" href="text/a.xhtml"/><item id="b" media-type="application/xhtml+xml" href="text/b%20page.xhtml"/></manifest><spine><itemref idref="b"/><itemref idref="a"/></spine></package>',
      'OEBPS/text/b page.xhtml':
        '<html><head><title>Ignore</title></head><body><h1>Preface</h1><style>hidden</style><p>Text &amp; <em>evidence</em>.</p><script>ignore</script></body></html>',
      'OEBPS/text/a.xhtml': '<html><body><p>Second chapter</p></body></html>'
    })
    const epub = await book(input)
    expect(epub.count).toBe(2)
    expect(await epub.chapter(1)).toBe('Preface\nText & evidence.')
    expect(await epub.chapter(2)).toBe('Second chapter')
  })
  it('uses slide order and internal relationships, reading pictures only on request', async () => {
    const image = new Uint8Array([1, 2, 3, 4])
    const input = packed({
      'ppt/presentation.xml': '<p:presentation><p:sldId r:id="z"/><p:sldId r:id="a"/></p:presentation>',
      'ppt/_rels/presentation.xml.rels':
        '<Relationships><Relationship Id="a" Type="x/slide" Target="slides/slide1.xml"/><Relationship Id="z" Type="x/slide" Target="slides/slide12.xml"/></Relationships>',
      'ppt/slides/slide1.xml': '<p:sld><a:p><a:t>Last</a:t></a:p></p:sld>',
      'ppt/slides/slide12.xml':
        '<p:sld><a:p><a:t>First</a:t><a:t> slide</a:t></a:p><a:blip r:embed="img"/><a:blip r:embed="web"/></p:sld>',
      'ppt/slides/_rels/slide12.xml.rels':
        '<Relationships><Relationship Id="img" Type="x/image" Target="../media/local.png"/><Relationship Id="web" Type="x/image" TargetMode="External" Target="https://example.org/photo.jpg"/><Relationship Id="n" Type="x/notesSlide" Target="../notesSlides/notesSlide2.xml"/></Relationships>',
      'ppt/notesSlides/notesSlide2.xml': '<p:notes><a:p><a:t>Speaker notes</a:t></a:p></p:notes>',
      'ppt/media/video.mp4': new Uint8Array(2 * 1024 * 1024),
      'ppt/media/local.png': image
    })
    const slides = await deck(input)
    expect(slides.count).toBe(2)
    const first = await slides.slide(1)
    expect(first).toMatchObject({ text: 'First slide', notes: 'Speaker notes', count: 1 })
    expect(await first.image(1)).toEqual(image)
    await expect(first.image(2)).rejects.toThrow(/No matching/)
    expect((await slides.slide(2)).text).toEqual('Last')
    expect(input.reads.reduce((n, bytes) => n + bytes, 0)).toBeLessThan(input.size / 2)
  })
  it('rejects non-local archive targets and broken files', async () => {
    const input = packed({
      'ppt/presentation.xml': '<p:presentation><p:sldId r:id="a"/></p:presentation>',
      'ppt/_rels/presentation.xml.rels':
        '<Relationships><Relationship Id="a" Type="x/slide" Target="../../file.xml"/></Relationships>'
    })
    await expect(deck(input)).rejects.toThrow(/damaged/)
    await expect(book({ size: 1, get: async () => new Uint8Array([1]) })).rejects.toThrow(/damaged/)
  })
  it('preserves page destinations when opening a link to a passage', () => {
    expect(pageFor('Slide 2')).toBe(2)
    expect(pageFor('Section 12 · Chapter 8')).toBe(12)
    expect(pageFor('Page 42')).toBe(42)
    expect(pageFor()).toBe(1)
  })
})
