<script lang="ts">
  import { call, fail, notify, type Deadline } from '../api'
  import Dialog from '../Dialog.svelte'
  import { Plus, ArrowRight, Copy, Trash2, CalendarDays, Search, X } from '../icons'
  import SheetIcon from '@lucide/svelte/icons/sheet'
  import Upload from '@lucide/svelte/icons/upload'
  import { templates } from './templates'
  import { address, type Sheet, type SheetMeta, type SheetData } from './model'
  let {
    linked,
    projectId,
    onall,
    onopen,
    ondoc,
    version
  }: {
    version: number
    linked?: Deadline
    projectId?: string
    onall: () => void
    onopen: (id: string) => void
    ondoc: (id: string) => void
  } = $props()
  let sheets = $state.raw<SheetMeta[]>([]),
    query = $state(''),
    busy = $state(false),
    loading = $state(true),
    deleting = $state<SheetMeta>(),
    file: HTMLInputElement
  let visible = $derived(sheets.filter((s) => s.title.toLowerCase().includes(query.trim().toLowerCase())))
  const colors = ['--accent', '--violet', '--accent', '--warning', '--accent']
  const dates = new Intl.DateTimeFormat(undefined, { month: 'short', day: 'numeric', year: 'numeric' })
  $effect(() => {
    void version
    const deadline_id = linked?.due_local ? linked.id : undefined
    let active = true
    loading = true
    call<SheetMeta[]>('list_sheets', { deadline_id, project_id: !deadline_id ? projectId : undefined })
      .then((rows) => {
        if (active) sheets = rows
      })
      .catch(fail)
      .finally(() => {
        if (active) loading = false
      })
    return () => {
      active = false
    }
  })
  async function create(
    title: string,
    data?: SheetData,
    deadline_id = linked?.due_local ? linked.id : undefined
  ) {
    const existing = new Set(sheets.map((s) => s.title))
    let name = title,
      n = 2
    while (existing.has(name)) name = title + ' ' + n++
    const { calculate } = await import('./engine')
    const sheet = await call<Sheet>('create_sheet', {
      title: name,
      project_id: projectId,
      deadline_id,
      cells: data?.cells,
      widths: data?.widths,
      values: calculate(data?.cells ?? {})
    })
    if (linked && !linked.due_local)
      await call('link_items', {
        from_kind: 'document',
        from_id: linked.id,
        to_kind: 'sheet',
        to_id: sheet.id,
        label: 'Uses'
      })
    onopen(sheet.id)
  }
  async function run(action: () => Promise<void>) {
    if (busy) return
    busy = true
    try {
      await action()
    } catch (e) {
      fail(e)
    } finally {
      busy = false
    }
  }
  async function duplicate(meta: SheetMeta) {
    const sheet = await call<Sheet>('get_sheet', { id: meta.id })
    await create(sheet.title + ' copy', sheet, sheet.deadline_id ?? undefined)
  }
  async function remove() {
    if (!deleting) return
    const { id, revision } = deleting
    await call('delete_sheet', { id, revision })
    sheets = sheets.filter((s) => s.id !== id)
    deleting = undefined
    notify('Sheet deleted')
  }
  async function importFile() {
    const input = file.files?.[0]
    file.value = ''
    if (!input) return
    const title = input.name.replace(/\.[^.]+$/, '').trim() || 'Imported sheet'
    if (input.size > 8 * 1024 * 1024) throw new Error('Choose a file up to 8 MB.')
    if (/\.xlsx$/i.test(input.name)) {
      const { importWorkbook } = await import('./importWorkbook')
      const data = await importWorkbook(await input.arrayBuffer())
      await create(title, data)
      if (data.warning) notify(data.warning)
      return
    }
    if (!/\.(csv|tsv|txt)$/i.test(input.name)) throw new Error('Choose an XLSX, CSV, TSV or TXT file.')
    const { parseDelimited } = await import('./io')
    const rows = parseDelimited(await input.text(), /\.tsv$/i.test(input.name) ? '\t' : undefined)
    const data: SheetData = { cells: {}, widths: {} }
    rows.forEach((row, r) =>
      row.forEach((raw, c) => {
        if (!raw) return
        data.cells[address(r, c)] = { raw }
        data.widths[c] = Math.min(280, Math.max(raw.length * 8 + 30, data.widths[c] ?? 110))
      })
    )
    await create(title, data)
  }
</script>

<section>
  <div class="heading">
    <h1>Sheets</h1>
    <div class="spacer"></div>
    <input
      hidden
      type="file"
      accept=".csv,.xlsx,.tsv,.txt"
      bind:this={file}
      onchange={() => run(importFile)}
    />
    <button
      class="secondary"
      disabled={busy}
      title="Import XLSX, CSV, TSV or TXT"
      onclick={() => file.click()}
    >
      <Upload size={16} />Import
    </button>
    <button class="primary" disabled={busy} onclick={() => run(() => create('Untitled sheet'))}>
      <Plus size={16} />Blank sheet
    </button>
  </div>
  {#if linked}
    <div class="linked">
      <button onclick={() => ondoc(linked!.id)}>
        <CalendarDays size={16} /><span class="clip">{linked.title}</span>
      </button>
      <span>New sheets will link to this {linked.due_local ? 'deadline' : 'document'}.</span>
      <button class="icon" title="Show all sheets" aria-label="Show all sheets" onclick={onall}>
        <X size={16} />
      </button>
    </div>
  {/if}
  <h2 class="templates-heading">Finance templates</h2>
  <div class="templates">
    {#each templates as template, i}
      <button
        class="template"
        disabled={busy}
        style:--tone={'var(' + colors[i] + ')'}
        onclick={() => run(() => create(template.title, template.create()))}
      >
        <svg class="preview" viewBox="0 0 172 66" fill="none" aria-hidden="true">
          <path
            d="M9 10H163M9 25H163M9 40H163M9 55H163"
            stroke="currentColor"
            opacity=".16"
            stroke-dasharray="3 3"
          />
          {#if i === 0}
            <path d="M10 12Q100 15 162 55H10Z" fill="currentColor" opacity=".12" />
            <path d="M10 12Q100 15 162 55" stroke="currentColor" stroke-width="2.5" />
            {#each [0, 0.25, 0.5, 0.75, 1] as t}<circle
                cx={10 + 180 * t - 28 * t * t}
                cy={12 + 6 * t + 37 * t * t}
                r="3.3"
                fill="currentColor"
              />{/each}
          {:else if i === 1 || i === 3}
            {#each [18, 30, 25, 38, 27, 43] as h, j}
              <rect x={12 + j * 26} y={55 - h} width="9" height={h} rx="2" fill="currentColor" />
              <rect
                x={22 + j * 26}
                y={55 - h * (i === 1 ? 0.55 : 1.07 - (j % 2) * 0.42)}
                width="8"
                height={h * (i === 1 ? 0.55 : 1.07 - (j % 2) * 0.42)}
                rx="2"
                fill="currentColor"
                opacity=".4"
              />
            {/each}
          {:else}
            <path
              d={i === 2 ? 'M10 52L32 37 50 42 73 22 96 29 120 17 139 21 162 7' : 'M10 55L162 8'}
              stroke="currentColor"
              stroke-width="2.5"
              stroke-linejoin="round"
            />
            <path
              d={i === 2 ? 'M10 54L162 25' : 'M10 38L162 25'}
              stroke="currentColor"
              stroke-width="2"
              opacity=".58"
              stroke-dasharray={i === 2 ? '4 3' : undefined}
            />
          {/if}
        </svg>
        <span>
          <strong>{template.title}</strong>
          <small>{template.description}</small>
        </span>
      </button>
    {/each}
  </div>
  <div class="heading recent">
    <h2>{linked ? 'Linked sheets' : 'My sheets'}</h2>
    {#if !loading && sheets.length}<small class="count" aria-live="polite">{visible.length}</small>{/if}
    <div class="spacer"></div>
    <label class="search">
      <Search size={15} /><input
        type="search"
        aria-label="Search sheets"
        placeholder="Search sheets"
        bind:value={query}
      />
    </label>
  </div>
  {#if loading || busy}
    <p class="muted empty">{loading ? 'Loading sheets…' : 'Working…'}</p>
  {:else}
    {#each visible as s (s.id)}
      <div class="item">
        <button class="open" onclick={() => onopen(s.id)}>
          <span class="symbol"><SheetIcon size={20} /></span>
          <span class="clip">
            {s.title}{#if s.deadline_title}<small class="clip">{s.deadline_title}</small>{/if}
          </span>
          {#if s.pending}<small class="pending">{s.pending} to review</small>{/if}
          <time datetime={s.updated_at}>{dates.format(new Date(s.updated_at))}</time>
        </button>
        <button
          class="icon"
          title="Duplicate"
          aria-label={'Duplicate ' + s.title}
          onclick={() => run(() => duplicate(s))}
        >
          <Copy size={15} />
        </button>
        <button class="icon" title="Delete" aria-label={'Delete ' + s.title} onclick={() => (deleting = s)}>
          <Trash2 size={15} />
        </button>
        <button class="icon" aria-label={'Open ' + s.title} onclick={() => onopen(s.id)}>
          <ArrowRight size={16} />
        </button>
      </div>
    {:else}
      <div class="empty">
        <SheetIcon size={28} />
        <h3>{query ? 'No matching sheets' : linked ? 'No sheets linked yet' : 'Your first sheet'}</h3>
        <p class="muted">
          {query
            ? 'Try a different name.'
            : 'Start with a blank sheet, try a template with sample figures, or import XLSX, CSV, TSV or TXT.'}
        </p>
      </div>
    {/each}
  {/if}
</section>
{#if deleting}
  <Dialog title="Delete sheet?" close={() => (deleting = undefined)}>
    <p>
      “{deleting.title}” and its data will be permanently removed. Linked deadlines and documents will stay in
      place.
    </p>
    <div class="actions">
      <button class="secondary" onclick={() => (deleting = undefined)}>Cancel</button><button
        class="primary"
        disabled={busy}
        onclick={() => run(remove)}
      >
        Delete sheet
      </button>
    </div>
  </Dialog>
{/if}

<style>
  section {
    max-width: 1290px;
    margin: auto;
    padding: var(--page-gutter) var(--page-gutter) 48px;
    container-type: inline-size;
  }
  h1 {
    margin: 0;
    font-size: var(--page-title);
  }
  h2 {
    margin: 0;
    font-size: 15px;
    letter-spacing: -0.02em;
  }
  .count {
    font-variant-numeric: tabular-nums;
  }
  .templates-heading {
    margin: 22px 0 10px;
  }
  .heading,
  .item,
  .linked,
  .search,
  .open {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .heading {
    flex-wrap: wrap;
  }
  .linked {
    padding: 5px 10px;
    border-radius: var(--radius);
    background: var(--tint);
    font-size: 13px;
    color: var(--accent);
    margin-top: 12px;
  }
  .linked button:first-child {
    min-width: 0;
    max-width: 48%;
    font-weight: 600;
  }
  .linked .icon {
    margin-left: auto;
  }

  .templates {
    display: grid;
    grid-template-columns: repeat(5, minmax(0, 1fr));
    gap: 10px;
  }
  .template {
    border: 1px solid var(--line);
    border-radius: var(--radius);
    flex-flow: column;
    justify-content: flex-start;
    align-items: stretch;
    background: var(--surface);
    padding: 5px;
    text-align: left;
    gap: 8px;
    min-width: 0;
  }
  .template:hover {
    border-color: var(--tone);
    box-shadow: 0 4px 12px color-mix(in srgb, var(--tone) 8%, transparent);
  }
  .preview {
    width: 100%;
    height: 54px;
    color: var(--tone);
    background: color-mix(in srgb, var(--tone) 8%, var(--surface));
    padding: 3px;
    border-radius: 4px;
  }
  .template strong {
    font-weight: 610;
    font-size: 13px;
    line-height: 1.25;
    letter-spacing: -0.02em;
  }
  .template span {
    display: grid;
    gap: 3px;
    padding: 0 6px 6px;
  }
  .template small {
    line-height: 1.35;
  }
  small,
  time {
    font-size: 12px;
    color: var(--muted);
    display: block;
    font-weight: 430;
  }
  .recent {
    margin: 24px 0 9px;
  }
  .search {
    gap: 8px;
    border-radius: var(--radius);
    border: 1px solid var(--control-border);
    padding: 0 9px;
    height: var(--control-height);
    color: var(--muted);
    background: var(--surface);
    max-width: 50%;
  }
  .search:focus-within {
    outline: 2px solid var(--accent);
  }
  .search input {
    font-size: 13px;
    outline: 0;
    background: transparent;
    min-width: 0;
    color: var(--ink);
    border: 0;
    width: 150px;
  }
  .item {
    border-top: 1px solid var(--line);
    gap: 4px;
    padding: 0 7px;
  }
  .item:hover {
    background: var(--hover);
  }
  .open {
    flex: 1;
    min-width: 0;
    text-align: left;
    font-weight: 550;
    padding: 7px 0;
    font-size: 13px;
    justify-content: start;
  }
  time {
    margin: 0 18px 0 auto;
    white-space: nowrap;
  }
  .symbol {
    display: grid;
    place-items: center;
    width: 30px;
    height: 30px;
    background: var(--tint);
    color: var(--accent);
    border-radius: var(--radius);
    flex: none;
  }
  .pending {
    background: var(--tint);
    color: var(--accent);
    border-radius: var(--radius);
    padding: 4px 9px;
    white-space: nowrap;
  }
  .empty {
    text-align: center;
    padding: 24px 16px;
    color: var(--accent);
    background: var(--surface);
    border: 1px dashed var(--control-border);
    border-radius: var(--radius);
  }
  .empty h3 {
    margin: 12px 0 6px;
    color: var(--ink);
  }
  .empty p {
    max-width: 400px;
    margin: auto;
  }
  @container (max-width:840px) {
    .templates {
      grid-template-columns: repeat(2, minmax(0, 1fr));
      gap: 7px;
    }
    .template {
      flex-flow: row;
      align-items: center;
    }
    .preview {
      flex: none;
      width: 70px;
      height: 44px;
    }
    .template span {
      padding: 3px;
    }
  }
  @container (max-width:570px) {
    .templates {
      grid-template-columns: minmax(0, 1fr);
      gap: 5px;
    }
    .template {
      padding: 4px;
      gap: 8px;
    }
    .template span {
      padding: 2px;
    }
    .preview {
      height: 34px;
    }
    .template small {
      display: none;
    }
    .linked span:not(.clip),
    time,
    .item > .icon:last-child {
      display: none;
    }
    .linked button:first-child {
      max-width: 85%;
    }
    .heading {
      gap: 6px;
    }
    .heading button {
      padding: 6px 9px;
    }
    .recent {
      margin-top: 18px;
    }
    .pending {
      padding: 3px 5px;
    }
  }
  @container (max-width:320px) {
    .heading button {
      padding: 6px;
      gap: 4px;
      font-size: 12px;
    }
    .item {
      padding: 0;
    }
    .open {
      gap: 5px;
    }
    .count {
      display: none;
    }
  }
</style>
