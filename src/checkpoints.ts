import { notify, workspaceIdentity } from './api'

type DraftKind = 'document' | 'sheet' | 'note'
type Snapshot = { revision: number; data: unknown }
export type Checkpoint = {
  key: string
  workspace: string
  epoch: string
  owner: string
  kind: DraftKind
  id: string
  title: string
  revision: number
  updated: number
  // JSON detaches Svelte proxies and lets the initial list skip document parsing.
  content: string
}

const storeName = 'checkpoints'
const owner = crypto.randomUUID()
const lockName = 'tauris-editor-'
const flushers = new Set<() => Promise<void>>()
const captures = new Set<() => Promise<void>>()

export function registerFlush(fn: () => Promise<void>) {
  flushers.add(fn)
  return () => {
    flushers.delete(fn)
  }
}
export async function flushEmbedded() {
  for (const flush of [...flushers]) await flush()
}
export async function capturePending() {
  await Promise.all([...captures].map((fn) => fn()))
}

let database: Promise<IDBDatabase> | undefined
function open() {
  return (database ??= new Promise<IDBDatabase>((resolve, reject) => {
    const request = indexedDB.open('tauris-recovery', 1)
    request.onupgradeneeded = () => {
      const drafts = request.result.createObjectStore(storeName, { keyPath: 'key' })
      drafts.createIndex('workspace', 'workspace')
    }
    request.onsuccess = () => resolve(request.result)
    request.onerror = () => reject(request.error)
    request.onblocked = () => reject(new Error('Close other Tauris tabs to open recovery storage.'))
  }).catch((e) => {
    database = undefined
    throw e
  }))
}

async function transact<T>(mode: IDBTransactionMode, run: (s: IDBObjectStore) => IDBRequest<T>): Promise<T> {
  const db = await open()
  return new Promise((resolve, reject) => {
    const tx = db.transaction(storeName, mode, mode === 'readwrite' ? { durability: 'strict' } : undefined)
    const request = run(tx.objectStore(storeName))
    tx.oncomplete = () => resolve(request.result)
    tx.onabort = () => reject(tx.error || request.error)
  })
}

// Give each mounted editor its own slot. An acknowledgement from one tab or
// editor instance must never clear the pending draft in another.
let release: (() => void) | undefined
function holdOwner() {
  if (!navigator.locks || release) return
  const closed = new Promise<void>((done) => {
    release = done
  })
  void navigator.locks
    .request(lockName + owner, () => closed)
    .catch(() => {
      release = undefined
    })
  window.addEventListener(
    'pagehide',
    () => {
      release?.()
      release = undefined
    },
    { once: true }
  )
}

let warned = false
function warning() {
  if (warned) return
  warned = true
  notify('Local recovery storage is unavailable. Keep this window open until your edits are saved.', true)
}

export function createCheckpoint(kind: DraftKind, id: string, title: string) {
  const key = crypto.randomUUID()
  let timer: number | undefined
  let get: (() => Snapshot) | undefined
  let writing: Promise<void> = Promise.resolve()
  let saved = false

  function queue(fn: () => Promise<unknown>) {
    writing = writing.then(fn).then(() => {}, warning)
    return writing
  }
  function capture() {
    clearTimeout(timer)
    timer = undefined
    const workspace = workspaceIdentity()
    if (!get || !workspace) return writing
    try {
      const { revision, data } = get()
      const draft: Checkpoint = {
        key,
        workspace: workspace.workspace_id,
        epoch: workspace.workspace_epoch,
        owner,
        kind,
        id,
        title,
        revision,
        updated: Date.now(),
        content: JSON.stringify(data)
      }
      holdOwner()
      get = undefined
      saved = true
      return queue(() => transact('readwrite', (store) => store.put(draft)))
    } catch {
      warning()
      return writing
    }
  }
  function schedule(snapshot: () => Snapshot) {
    get = snapshot
    // A trailing debounce alone can starve recovery on continuous typing.
    timer ??= window.setTimeout(capture, 900)
  }
  function acknowledged() {
    clearTimeout(timer)
    timer = undefined
    get = undefined
    if (!saved) return writing
    saved = false
    return queue(() => transact('readwrite', (store) => store.delete(key)))
  }
  function dispose() {
    captures.delete(capture)
    void capture()
  }
  captures.add(capture)
  return { schedule, capture, acknowledged, dispose }
}

export async function listCheckpoints(): Promise<Checkpoint[]> {
  const workspace = workspaceIdentity()
  if (!workspace) return []
  try {
    const drafts: Checkpoint[] = await transact('readonly', (s) =>
      s.index('workspace').getAll(workspace.workspace_id)
    )
    if (!drafts.length) return []
    const active = new Set((await navigator.locks?.query?.())?.held?.map((lock) => lock.name))
    return drafts
      .filter((d) => d.owner !== owner && !active.has(lockName + d.owner))
      .sort((a, b) => b.updated - a.updated)
  } catch {
    warning()
    return []
  }
}

// Claim only while the user acts, then re-read after acquiring the lock.
// A second recovery window should never create a duplicate copy.
export async function resolveCheckpoint(draft: Checkpoint, action: () => Promise<void>) {
  const apply = async () => {
    const current: Checkpoint | undefined = await transact('readonly', (s) => s.get(draft.key))
    if (
      !current ||
      current.owner !== draft.owner ||
      current.updated !== draft.updated ||
      current.content !== draft.content ||
      current.workspace !== workspaceIdentity()?.workspace_id
    )
      throw new Error('This draft changed in another window. Reload Tauris to review it again.')
    await action()
    await transact('readwrite', (s) => s.delete(draft.key))
  }
  if (!navigator.locks) return apply()
  await navigator.locks.request(lockName + draft.owner, { ifAvailable: true }, async (lock) => {
    if (!lock) throw new Error('This draft is active in another window.')
    await apply()
  })
}
