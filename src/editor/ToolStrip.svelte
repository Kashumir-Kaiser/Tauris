<script lang="ts">
  import { ChevronDown } from '../icons'
  import More from './More.svelte'
  import type { Tool } from './actions'

  let {
    label,
    tools,
    formatLabel,
    formats,
    value,
    onformat
  }: {
    label: string
    tools: Tool[]
    formatLabel: string
    formats: Record<string, string>
    value: string
    onformat: (value: string) => void
  } = $props()

  let width = $state(0)
  const button = 32,
    gap = 2,
    separator = 9
  let selectWidth = $derived(width < 320 ? 102 : 111)
  // Reserve the space needed for icons and group separators first. Spend any
  // remaining width on text labels. No offscreen controls or measuring clones.
  let layout = $derived.by(() => {
    const order = tools.slice().sort((a, b) => a.priority - b.priority)
    const selected = new Set<Tool>()
    const groups = new Set<string | undefined>()
    let room = width - selectWidth
    for (const tool of order) {
      const cost = button + gap + (groups.has(tool.group) ? 0 : separator)
      const more = selected.size === tools.length - 1 ? 0 : button + gap
      if (room < cost + more) break
      room -= cost
      selected.add(tool)
      groups.add(tool.group)
    }
    const extra = tools.filter((t) => !selected.has(t))
    if (extra.length) room -= button + gap
    const captions = new Set<Tool>()
    for (const tool of order) {
      if (!selected.has(tool) || !tool.captionWidth || room < tool.captionWidth - button) continue
      room -= tool.captionWidth - button
      captions.add(tool)
    }
    const shown = tools.filter((t) => selected.has(t))
    return {
      history: shown.filter((t) => t.group === 'history'),
      tools: shown.filter((t) => t.group !== 'history'),
      extra,
      captions
    }
  })
</script>

{#snippet control(tool: Tool, separated = false)}
  <button
    class={{ separated }}
    style:width={(layout.captions.has(tool) ? tool.captionWidth : button) + 'px'}
    title={tool.title ?? (tool.shortcut ? tool.name + ' (' + tool.shortcut + ')' : tool.name)}
    aria-label={tool.name}
    aria-pressed={tool.pressed}
    disabled={tool.disabled}
    onclick={tool.run}
  >
    <tool.icon size={16} />{#if layout.captions.has(tool)}{tool.caption ?? tool.name}{/if}
  </button>
{/snippet}

<div class="toolbar">
  <div class="strip" role="group" aria-label={label} bind:clientWidth={width}>
    {#each layout.history as tool (tool.name)}
      {@render control(tool)}
    {/each}
    <label class={{ separated: layout.history.length > 0 }} style:width={selectWidth + 'px'}>
      <select
        aria-label={formatLabel}
        title={formatLabel}
        {value}
        onchange={(e) => onformat(e.currentTarget.value)}
      >
        {#each Object.entries(formats) as [key, text]}<option value={key}>{text}</option>{/each}
      </select>
      <ChevronDown size={13} />
    </label>
    {#each layout.tools as tool, i (tool.name)}
      {@render control(tool, !i || tool.group !== layout.tools[i - 1].group)}
    {/each}
    {#if layout.extra.length}
      <More label="More tools" actions={layout.extra} />
    {/if}
  </div>
</div>

<style>
  .toolbar {
    flex: none;
    border-bottom: 1px solid var(--line);
    background: var(--bg);
    padding: 4px max(6px, calc(var(--page-gutter) - 8px));
    color: var(--ink);
    font-size: 13px;
  }
  .strip {
    display: flex;
    align-items: center;
    gap: 2px;
  }
  button,
  label {
    display: flex;
    position: relative;
    align-items: center;
    justify-content: center;
    gap: 5px;
    height: var(--control-height);
    border-radius: var(--radius);
    flex: none;
    white-space: nowrap;
    font-size: 12.5px;
    font-weight: 500;
  }
  .separated {
    margin-left: 9px;
  }
  .separated::before {
    content: '';
    position: absolute;
    left: -6px;
    height: 17px;
    width: 1px;
    background: var(--line);
  }
  button:enabled:hover,
  label:hover {
    background: var(--hover);
  }
  button:disabled {
    opacity: 0.58;
  }
  button[aria-pressed='true'] {
    box-shadow: inset 0 -2px var(--accent);
    background: var(--tint);
    color: var(--accent);
  }
  select {
    border: none;
    color: inherit;
    background: transparent;
    border-radius: inherit;
    appearance: none;
    height: 100%;
    padding: 0 18px 0 7px;
    width: 100%;
    text-overflow: ellipsis;
    cursor: pointer;
  }
  option {
    background: var(--surface);
    color: var(--ink);
  }
  label :global(svg) {
    position: absolute;
    right: 5px;
    pointer-events: none;
  }
</style>
