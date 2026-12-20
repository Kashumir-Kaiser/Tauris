<script lang="ts">
  import { untrack } from 'svelte'
  import Dialog from '../Dialog.svelte'
  import { ArrowRight, Search } from '../icons'
  import { functions, numericInput, solve } from './engine'
  import { display, type Cells } from './model'

  let {
    mode,
    cells,
    active,
    range,
    oninsert,
    onapply,
    close
  }: {
    mode: 'functions' | 'solve'
    cells: Cells
    active: string
    range: string
    oninsert: (formula: string) => void
    onapply: (key: string, value: number) => void
    close: () => void
  } = $props()

  const categories = Array.from(new Set(functions.map((fn) => fn.category)))
  const acceptsRange = new Set([
    'SUM',
    'PRODUCT',
    'SUMPRODUCT',
    'AVERAGE',
    'MIN',
    'MAX',
    'MEDIAN',
    'COUNT',
    'COUNTA',
    'COUNTBLANK',
    'VAR.S',
    'VAR.P',
    'STDEV.S',
    'STDEV.P',
    'IRR',
    'AND',
    'OR',
    'CONCAT'
  ])
  let query = $state(''),
    category = $state('')
  let term = $derived(query.trim().replace(/^=/, '').toUpperCase())
  let filtered = $derived(
    functions.filter(
      (fn) =>
        (!category || category === fn.category) &&
        (fn.syntax + ' ' + fn.description + ' ' + fn.category).toUpperCase().includes(term)
    )
  )
  let multi = $derived(range.includes(':'))
  function insert(fn: (typeof functions)[number]) {
    const argument = multi && acceptsRange.has(fn.name) ? range + ')' : fn.syntax.endsWith('()') ? ')' : ''
    oninsert('=' + fn.name + '(' + argument)
    close()
  }

  function isFormula(key: string) {
    return cells[key]?.raw.trimStart().startsWith('=')
  }
  const initial = untrack(() => {
    if (mode !== 'solve') return { target: '', variable: '' }
    const input = cells[active]?.raw ?? ''
    return {
      target: isFormula(active) ? active : (Object.keys(cells).find(isFormula) ?? ''),
      variable: input && typeof numericInput(input) === 'number' ? active : ''
    }
  })
  let target = $state(initial.target)
  let variable = $state(initial.variable)
  let goal = $state('')
  let error = $state('')
  let preview = $state.raw<{ target: string; key: string; input: number; result: number; source: Cells }>()
  const normalized = (key: string) => key.trim().toUpperCase().replaceAll('$', '')
  let expression = $derived(cells[normalized(target)]?.raw)
  function reset() {
    preview = undefined
    error = ''
  }
  function run(event: SubmitEvent) {
    event.preventDefault()
    reset()
    try {
      const value = numericInput(goal)
      if (typeof value !== 'number') throw new Error('Enter a number such as 100 or 5%.')
      const solved = solve(cells, target, value, variable)
      preview = { target: normalized(target), key: normalized(variable), ...solved, source: cells }
    } catch (problem) {
      error = problem instanceof Error ? problem.message : 'Check the formula and try again.'
    }
  }
  function apply() {
    if (!preview || preview.source !== cells) return
    onapply(preview.key, preview.input)
    close()
  }
</script>

{#if mode === 'functions'}
  <Dialog title="Insert function" {close}>
    <div class="filters">
      <label class="search">
        <Search size={16} />
        <input
          type="search"
          aria-label="Search functions"
          placeholder="Search functions"
          bind:value={query}
          onkeydown={(event) => {
            if (event.key === 'Enter' && filtered[0]) {
              event.preventDefault()
              insert(filtered.find((fn) => fn.name === term) ?? filtered[0])
            }
          }}
        />
      </label>
      <select aria-label="Function category" bind:value={category}>
        <option value="">All categories</option>
        {#each categories as item}
          <option value={item}>{item}</option>
        {/each}
      </select>
    </div>
    {#if multi}
      <p class="context">Functions like SUM use the selected range <strong>{range}</strong>.</p>
    {:else}
      <p class="context">Insert into <strong>{active}</strong>. Brackets mark optional arguments.</p>
    {/if}
    {#key query + category}
      <div class="choices">
        {#each filtered as fn, i (fn.name)}
          {#if fn.category !== filtered[i - 1]?.category}
            <h3 class="eyebrow">{fn.category}</h3>
          {/if}
          <button class="choice" onclick={() => insert(fn)}>
            <span>
              <code><strong>{fn.name}</strong>{fn.syntax.slice(fn.name.length)}</code>
              <small>{fn.description}</small>
            </span>
            <ArrowRight size={15} />
          </button>
        {:else}
          <p class="muted">No matches. Try a name like PMT or select All categories.</p>
        {/each}
      </div>
    {/key}
  </Dialog>
{:else}
  <Dialog title="Find X" {close}>
    <p class="muted">
      Find the input needed to reach a goal. For example, change the loan amount until the monthly payment is
      100.
    </p>
    <form onsubmit={run} oninput={reset}>
      <div class="fields">
        <label>Target cell<input placeholder="B7" spellcheck="false" required bind:value={target} /></label>
        <label>Target value<input placeholder="100" inputmode="decimal" required bind:value={goal} /></label>
        <label>
          Changing cell<input placeholder="B3" spellcheck="false" required bind:value={variable} />
        </label>
      </div>
      {#if expression?.trimStart().startsWith('=')}
        <code class="formula">{expression}</code>
      {:else}
        <small>Choose a formula for the target and a number or blank for the input.</small>
      {/if}
      {#if error}
        <p class="error" role="alert">{error}</p>
      {/if}
      {#if preview && preview.source === cells}
        <div class="preview" role="status">
          <div>
            <span>Set {preview.key} to</span><strong title={String(preview.input)}>
              {display(preview.input, cells[preview.key])}
            </strong>
          </div>
          <ArrowRight size={18} />
          <div>
            <span>{preview.target} becomes</span><strong>
              {display(preview.result, cells[preview.target])}
            </strong>
          </div>
        </div>
      {/if}
      <div class="actions">
        <button type="button" class="secondary" onclick={close}>Cancel</button>
        {#if preview && preview.source === cells}
          <button class="primary" type="button" onclick={apply}>Apply</button>
        {:else}
          <button class="primary" type="submit">Solve</button>
        {/if}
      </div>
    </form>
  </Dialog>
{/if}

<style>
  .filters,
  .choice,
  .actions,
  .preview,
  .search {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  select,
  .search,
  .fields input {
    min-width: 0;
    background: var(--surface);
    color: var(--ink);
    border: 1px solid var(--control-border);
    border-radius: 8px;
    padding: 8px 10px;
    font-size: 13px;
  }
  .search {
    flex: 1;
    color: var(--muted);
    gap: 7px;
  }
  .search:focus-within {
    outline: 2px solid var(--accent);
    outline-offset: 1px;
  }
  .search input {
    border: none;
    outline: none;
    background: transparent;
    min-width: 0;
    width: 100%;
    color: var(--ink);
  }
  .context {
    font-size: 12px;
    color: var(--muted);
    margin: 12px 0;
  }
  .choices {
    height: min(360px, 44dvh);
    overflow: auto;
    overscroll-behavior: contain;
    scroll-padding-top: 36px;
  }
  h3.eyebrow {
    margin: 0;
    background: var(--paper);
    padding: 7px 9px;
    position: sticky;
    top: 0;
    border-radius: 6px;
  }
  .choice {
    padding: 10px;
    width: 100%;
    justify-content: space-between;
    text-align: left;
    color: var(--accent);
    border-radius: 8px;
  }
  .choice:hover,
  .choice:focus-visible {
    background: var(--tint);
    outline-offset: -2px;
  }
  code {
    font-size: 12px;
    line-height: 1.5;
    overflow-wrap: anywhere;
    color: var(--ink);
  }
  code strong {
    color: var(--accent);
    font-size: 14px;
  }
  small {
    display: block;
    font-size: 12px;
    color: var(--muted);
    margin-top: 4px;
  }
  .fields {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 10px;
    margin: 16px 0 10px;
  }
  .fields label {
    min-width: 0;
    font-size: 12px;
    font-weight: 550;
  }
  .fields input {
    display: block;
    width: 100%;
    margin-top: 4px;
    font-weight: 450;
    font-variant-numeric: tabular-nums;
  }
  .formula {
    display: block;
    overflow: auto;
    max-height: 65px;
    padding: 8px 10px;
    border-radius: 8px;
    background: var(--paper);
  }
  .preview {
    margin-top: 16px;
    background: var(--tint);
    color: var(--accent);
    border-radius: 10px;
    padding: 12px 14px;
    font-size: 12px;
  }
  .preview div {
    min-width: 0;
    flex: 1;
    overflow-wrap: anywhere;
  }
  .preview strong {
    display: block;
    font-size: 16px;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
  }
  .error {
    margin-top: 12px;
  }
  .actions {
    justify-content: flex-end;
    margin-top: 20px;
  }
  @media (max-width: 410px) {
    .fields {
      grid-template-columns: 1fr 1fr;
    }
    .filters {
      flex-wrap: wrap;
    }
    .search {
      flex-basis: 100%;
    }
  }
</style>
