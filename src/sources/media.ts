import { sourceInput, type Source } from './files'

export async function jpeg(canvas: HTMLCanvasElement) {
  return new Promise<Blob>((resolve, reject) =>
    canvas.toBlob(
      (blob) => (blob ? resolve(blob) : reject(new Error('Could not draw this image.'))),
      'image/jpeg',
      0.89
    )
  )
}

export async function raster(bytes: Uint8Array<ArrayBuffer>, size: number) {
  const blob = new Blob([bytes])
  const bitmap = await createImageBitmap(blob)
  try {
    const scale = Math.min(1, size / Math.max(bitmap.width, bitmap.height))
    const canvas = document.createElement('canvas')
    canvas.width = Math.max(1, Math.floor(bitmap.width * scale))
    canvas.height = Math.max(1, Math.floor(bitmap.height * scale))
    const context = canvas.getContext('2d')
    if (!context) throw new Error('Cannot create a picture preview.')
    context.fillStyle = 'white'
    context.fillRect(0, 0, canvas.width, canvas.height)
    context.drawImage(bitmap, 0, 0, canvas.width, canvas.height)
    return canvas
  } finally {
    bitmap.close()
  }
}

export async function picture(source: Source, page: number, index = 1, size = 1800) {
  const input = sourceInput(source)
  if (source.format === 'pdf') {
    const pdf = await (await import('./pdf')).openPdf(input)
    try {
      return await pdf.render(page, size)
    } finally {
      await pdf.close()
    }
  }
  if (source.format === 'pptx') {
    const deck = await (await import('./archive')).deck(input)
    const slide = await deck.slide(page)
    return raster(await slide.image(index), size)
  }
  if (['png', 'jpg'].includes(source.format) && page === 1 && index === 1) {
    if (source.size > 48 * 1024 * 1024)
      throw new Error('Download the original to view pictures larger than 48 MiB.')
    return raster(await input.get(0, input.size), size)
  }
  throw new Error('No preview available for this page.')
}

export async function recognize(canvas: HTMLCanvasElement, progress: (label: string) => void) {
  progress('Starting English OCR…')
  const { createWorker, OEM } = await import('tesseract.js')
  const worker = await createWorker('eng', OEM.LSTM_ONLY, {
    workerPath: '/reader/ocr.js',
    workerBlobURL: false,
    corePath: '/reader/ocr-core.js',
    langPath: '/reader',
    cacheMethod: 'none',
    logger: ({ status, progress: amount }) => {
      if (status === 'recognizing text') progress('Reading text · ' + Math.floor(amount * 100) + '%')
    },
    errorHandler: () => {}
  })
  try {
    const result = await worker.recognize(canvas)
    const text = result.data.text.trim()
    if (!text) throw new Error('No readable English text was detected.')
    return text
  } finally {
    await worker.terminate()
  }
}
