<script lang="ts" module>
  export type Hit = {
    id?: string
    project_id?: string
    page?: number
    document_id?: string
    locator?: string
    block_id?: string
    sheet_id?: string
    note_id?: string
    deadline_id?: string | null
    title: string
    snippet?: string
    kind: string
  }
</script>

<script lang="ts">
  import { entityVersion } from './entities/changes'
  import { call, fail } from './api'
  import { BookOpen, CalendarDays, CircleAlert, Files, Folder, NotebookPen } from './icons'
  import Tag from '@lucide/svelte/icons/tag'
  import SheetIcon from '@lucide/svelte/icons/sheet'
  import Dialog from './Dialog.svelte'
  import type { Item } from './project'

  let { close, openHit }: { close: () => void; openHit: (hit: Hit) => void } = $props()
  let query = $state(''),
    hits = $state.raw<Hit[]>([]),
    finding = $state(false)
  let list: HTMLDivElement
  const icons: Record<string, typeof Files> = {
    issue: CircleAlert,
    entity: Tag,
    project: Folder,
    source: BookOpen,
    note: NotebookPen,
    sheet: SheetIcon,
    deadline: CalendarDays
  }
  async function latest() {
    const recent = await call<Item[]>('list_items', { limit: 20 })
    const seen = new Set<string>()
    return recent
      .filter((item) => {
        // A scheduled draft and its deadline share one entry.
        const key = ['deadline', 'document'].includes(item.kind)
          ? 'draft:' + (item.deadline_id || item.id)
          : item.kind + ':' + item.id
        if (seen.has(key)) return false
        seen.add(key)
        return true
      })
      .slice(0, 8)
      .map(({ kind, id, title, project_id, updated_at }) => ({
        kind,
        id,
        title,
        project_id: project_id ?? undefined,
        snippet: new Date(updated_at).toLocaleDateString(undefined, {
          day: 'numeric',
          month: 'short',
          year: 'numeric'
        })
      }))
  }
  $effect(() => {
    void $entityVersion
    const q = query.trim()
    let active = true
    finding = true
    hits = []
    const timer = setTimeout(
      async () => {
        try {
          const result = q ? await call<Hit[]>('search_workspace', { query: q }) : await latest()
          if (active) hits = result
        } catch (e) {
          if (active) fail(e)
        } finally {
          if (active) finding = false
        }
      },
      q ? 110 : 0
    )
    return () => {
      active = false
      clearTimeout(timer)
    }
  })

  function move(e: KeyboardEvent) {
    if (!['ArrowDown', 'ArrowUp'].includes(e.key) || !hits.length || e.isComposing) return
    e.preventDefault()
    const targets = [...list.querySelectorAll<HTMLElement>('input,button')]
    const i = targets.indexOf(e.target as HTMLElement)
    targets[(i + targets.length + (e.key === 'ArrowDown' ? 1 : -1)) % targets.length].focus()
  }
</script>

<Dialog title="Search workspace" {close}>
  <div bind:this={list}>
    <form
      onsubmit={(e) => {
        e.preventDefault()
        if (hits[0] && !finding) openHit(hits[0])
      }}
    >
      <input
        class="palette-query"
        type="search"
        onkeydown={move}
        aria-label="Search workspace"
        placeholder="Search by title, phrase, $ticker or @entity…"
        bind:value={query}
      />
    </form>
    <h3 class="eyebrow">{query.trim() ? 'Results' : 'Recent work'}</h3>
    <div class="matches" aria-busy={finding}>
      {#each hits as hit}
        {const Icon = $derived(icons[hit.kind.toLowerCase()] || Files)}
        <button class="result" onkeydown={move} onclick={() => openHit(hit)}>
          <Icon size={17} /><span>
            <strong>{hit.title}</strong>{#if hit.snippet}<small>{hit.snippet}</small>{/if}
          </span>
          <small class="kind">{hit.kind}</small>
        </button>
      {:else}
        <p class="muted" role="status">
          {finding ? 'Searching…' : query.trim() ? 'No matches found.' : 'Your recent work will appear here.'}
        </p>
      {/each}
    </div>
  </div>
</Dialog>

<style>
  .matches {
    max-height: min(48dvh, 425px);
    overflow-y: auto;
    padding: 3px;
    margin: -3px;
  }
  .matches button:focus-visible {
    outline-offset: -2px;
    background: var(--hover);
  }
  strong {
    font-weight: 560;
  }
  .kind {
    text-transform: capitalize;
  }
</style>
