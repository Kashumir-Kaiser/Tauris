<script lang="ts">
  import { untrack } from 'svelte'
  import { call, type Project } from '../api'
  import Dialog from '../Dialog.svelte'
  import { categories, type Entity, type Category } from './model'
  let {
    entity,
    query = '',
    projects = [],
    onclose,
    onsaved
  }: {
    entity?: Entity
    query?: string
    projects?: Project[]
    onclose: () => void
    onsaved: (e: Entity) => void
  } = $props()
  const initial = untrack(() => ({ entity, query }))
  let name = $state(
    initial.entity?.name ??
      (initial.query.startsWith('$') ? '' : initial.query.replace(/^@\{?/, '').replace(/\}$/, ''))
  )
  let kind = $state<Category>(initial.entity?.kind ?? (initial.query.startsWith('@') ? 'topic' : 'ticker'))
  let symbol = $state(
    initial.entity?.symbol ??
      (initial.query.startsWith('$') ? initial.query.slice(1).split(':').pop() || '' : '')
  )
  let exchange = $state(
    initial.entity?.exchange ??
      (initial.query.startsWith('$') && initial.query.includes(':')
        ? initial.query.slice(1).split(':')[0]
        : '')
  )
  let aliases = $state(initial.entity?.aliases.join(', ') ?? '')
  let project = $state(''),
    error = $state(''),
    busy = $state(false)
  async function save(e: SubmitEvent) {
    e.preventDefault()
    e.stopPropagation()
    if (busy) return
    error = ''
    busy = true
    try {
      const result = await call<Entity>(entity ? 'update_entity' : 'create_entity', {
        id: initial.entity?.id,
        revision: initial.entity?.revision,
        name: name.trim(),
        kind,
        symbol: kind === 'ticker' ? symbol.trim().replace(/^\$/, '').toUpperCase() : undefined,
        exchange: kind === 'ticker' ? exchange.trim().toUpperCase() || null : undefined,
        project_id: project || undefined,
        aliases: [
          ...new Set(
            aliases
              .split(',')
              .map((a) => a.trim())
              .filter(Boolean)
          )
        ]
      })
      onsaved(result)
    } catch (problem) {
      error = problem instanceof Error ? problem.message : String(problem)
    } finally {
      busy = false
    }
  }
</script>

<Dialog
  title={entity ? 'Edit entity' : 'New entity'}
  close={() => {
    if (!busy) onclose()
  }}
>
  <form onsubmit={save}>
    <label>
      Type<select aria-label="Entity type" bind:value={kind} disabled={!!entity}>
        {#each Object.entries(categories) as [key, title]}<option value={key}>{title}</option>{/each}
      </select>
    </label>
    <label>
      Name<input
        aria-label="Entity name"
        required
        placeholder={kind === 'ticker' ? 'Apple Inc.' : 'Full name'}
        bind:value={name}
      />
    </label>
    {#if kind === 'ticker'}
      <div class="pair">
        <label>
          Symbol<input
            required
            placeholder="AAPL"
            bind:value={symbol}
            autocapitalize="characters"
            spellcheck="false"
          />
        </label>
        <label>
          Exchange<input
            placeholder="NASDAQ"
            bind:value={exchange}
            autocapitalize="characters"
            spellcheck="false"
          />
        </label>
      </div>
    {/if}
    <label>Aliases<input placeholder="Other names, separated by commas" bind:value={aliases} /></label>
    <small>Names and aliases suggest tags for you to confirm. Explicit mentions link automatically.</small>
    {#if !entity && projects.length}
      <label>
        Project<select bind:value={project}>
          <option value="">No project</option>
          {#each projects as p}<option value={p.id}>{p.name}</option>{/each}
        </select>
      </label>
    {/if}
    {#if error}<div class="error" role="alert">{error}</div>{/if}
    <footer>
      <button type="button" class="secondary" onclick={onclose} disabled={busy}>Cancel</button><button
        class="primary"
        disabled={busy}
      >
        {entity ? 'Save changes' : 'Create entity'}
      </button>
    </footer>
  </form>
</Dialog>

<style>
  form,
  label {
    display: grid;
    min-width: 0;
    gap: 10px;
  }
  label {
    font-weight: 540;
    color: var(--muted);
    font-size: 12px;
    gap: 4px;
  }
  .pair {
    display: grid;
    gap: 10px;
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  input,
  select {
    font-size: 13px;
    min-width: 0;
    width: 100%;
    font-weight: 450;
    color: var(--ink);
    padding: 5px 8px;
    background: var(--surface);
    border: 1px solid var(--control-border);
    border-radius: var(--radius);
    min-height: var(--control-height);
  }
  small {
    font-size: 12px;
    color: var(--muted);
    margin-top: -4px;
  }
  footer {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 8px;
  }
</style>
