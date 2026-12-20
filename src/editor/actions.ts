import type { Bold } from '../icons'

export type Action = {
  name: string
  icon: typeof Bold
  run: () => void
  title?: string
  shortcut?: string
  pressed?: boolean
  disabled?: boolean
  group?: string
  count?: number
}

export type Tool = Action & {
  /** Smaller values stay in the strip longer as its container shrinks. */
  priority: number
  caption?: string
  captionWidth?: number
}
