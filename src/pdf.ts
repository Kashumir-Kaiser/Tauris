import type { Content } from 'pdfmake/interfaces'

// Load the PDF renderer and its local font files only when a PDF is requested.
export async function pdfBlob(content: Content[], landscape = false): Promise<Blob> {
  const [{ default: pdf }, { default: fonts }] = await Promise.all([
    import('pdfmake/build/pdfmake'),
    import('pdfmake/build/vfs_fonts')
  ])
  const file = pdf.createPdf(
    {
      pageSize: 'A4',
      pageOrientation: landscape ? 'landscape' : 'portrait',
      pageMargins: landscape ? [30, 30, 30, 42] : [48, 48, 48, 56],
      defaultStyle: { font: 'Roboto', fontSize: 11, color: '#202d28' },
      footer: (page, total) => ({
        text: page + ' / ' + total,
        alignment: 'right',
        fontSize: 9,
        color: '#515f58',
        margin: [0, 12, 32, 0]
      }),
      content
    },
    undefined,
    undefined,
    fonts
  )
  return new Promise<Blob>((resolve, reject) => {
    const timeout = setTimeout(
      () => reject(new Error('PDF generation timed out. Try a smaller selection.')),
      60000
    )
    file.getBlob((blob) => {
      clearTimeout(timeout)
      resolve(blob)
    })
  })
}
