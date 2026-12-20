import { call } from '../api'
import type { Cell } from './model'

export type PictureRef = NonNullable<Cell['image']>

function mime(header: Uint8Array) {
  if (header[0] === 0xff && header[1] === 0xd8 && header[2] === 0xff) return 'image/jpeg'
  if ([137, 80, 78, 71, 13, 10, 26, 10].every((byte, i) => header[i] === byte)) return 'image/png'
  throw new Error('Choose a PNG or JPEG picture.')
}

export async function validatePicture(file: File) {
  if (file.size > 8 * 1024 * 1024) throw new Error('Choose a picture up to 8 MB.')
  const type = mime(new Uint8Array(await file.slice(0, 8).arrayBuffer()))
  const preview = new Image()
  preview.src = URL.createObjectURL(file.slice(0, file.size, type))
  try {
    await preview.decode()
  } catch {
    throw new Error('This picture could not be opened. Choose another PNG or JPEG file.')
  } finally {
    URL.revokeObjectURL(preview.src)
  }
}

async function pictureUrl(id: string) {
  const { data } = await call<{ data: string }>('read_file', { id })
  const binary = atob(data)
  const bytes = new Uint8Array(binary.length)
  for (let i = 0; i < bytes.length; i++) bytes[i] = binary.charCodeAt(i)
  return URL.createObjectURL(new Blob([bytes], { type: mime(bytes) }))
}

// Grid cells and a dialog can show the same attachment. Keep a single object
// URL until its last view disappears, including while the file is loading.
const active = new Map<string, { url: Promise<string>; uses: number }>()
export function acquirePicture(id: string) {
  const entry = active.get(id) ?? { url: pictureUrl(id), uses: 0 }
  entry.uses++
  active.set(id, entry)
  return {
    url: entry.url,
    release() {
      if (--entry.uses === 0) {
        active.delete(id)
        void entry.url.then(
          (url) => URL.revokeObjectURL(url),
          () => {}
        )
      }
    }
  }
}
