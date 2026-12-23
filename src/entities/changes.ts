import { writable } from 'svelte/store'

// Some entity surfaces (including the document editor) stay mounted across
// workspace changes. Refresh them independently of ordinary autosaves.
export const entityVersion = writable(0)
