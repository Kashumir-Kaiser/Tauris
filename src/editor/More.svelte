<script lang="ts">
  import { tick } from 'svelte'
  import Ellipsis from '@lucide/svelte/icons/ellipsis'
  import Check from '@lucide/svelte/icons/check'
  import type { Action } from './actions'

  let { label, actions }: { label: string; actions: Action[] } = $props()
  const id = $props.id()
  let opened = $state(false)
  let above = $state(false)
  let trigger: HTMLButtonElement
  let popup = $state<HTMLDivElement>()
  function close() {
    opened = false
    trigger.focus({ preventScroll: true })
  }
  function items() {
    return Array.from(popup?.querySelectorAll<HTMLButtonElement>('button:enabled') ?? [])
  }
  async function open(last = false) {
    above = false
    opened = true
    await tick()
    if (
      popup &&
      popup.getBoundingClientRect().bottom > window.innerHeight - 6 &&
      trigger.getBoundingClientRect().top > popup.offsetHeight + 6
    ) {
      above = true
      await tick()
    }
    items()
      .at(last ? -1 : 0)
      ?.focus()
  }
  function handleKeys(event: KeyboardEvent) {
    const { key } = event
    if (!['Escape', 'ArrowUp', 'ArrowDown', 'Home', 'End'].includes(key)) return
    if (!opened && key === 'Escape') return
    event.stopPropagation()
    event.preventDefault()
    if (key === 'Escape') return close()
    if (!opened) return void open(key === 'ArrowUp' || key === 'End')
    const buttons = items()
    const current = buttons.indexOf(document.activeElement as HTMLButtonElement)
    const index =
      key === 'Home' ? 0 : key === 'End' ? -1 : (current + (key === 'ArrowDown' ? 1 : -1)) % buttons.length
    buttons.at(index)?.focus()
  }
  $effect(() => {
    if (!opened) return
    function dismiss(event: Event) {
      if (!trigger.contains(event.target as Node) && !popup?.contains(event.target as Node)) opened = false
    }
    document.addEventListener('pointerdown', dismiss, true)
    document.addEventListener('focusin', dismiss, true)
    return () => {
      document.removeEventListener('pointerdown', dismiss, true)
      document.removeEventListener('focusin', dismiss, true)
    }
  })
</script>

<div class="more">
  <button
    bind:this={trigger}
    class="icon"
    aria-label={label}
    title={label}
    aria-expanded={opened}
    aria-controls={opened ? id : undefined}
    onkeydown={handleKeys}
    onclick={() => (opened ? close() : open())}
  >
    <Ellipsis size={18} />
  </button>
  {#if opened}
    <div {id} bind:this={popup} class={['popup', { above }]} role="group" aria-label={label}>
      {#each actions as action, i (action.name)}
        <button
          class={{ separated: i > 0 && action.group !== actions[i - 1].group }}
          disabled={action.disabled}
          aria-label={action.name}
          aria-pressed={action.pressed}
          title={action.title}
          onkeydown={handleKeys}
          onclick={() => {
            close()
            action.run()
          }}
        >
          <action.icon size={16} /><span>{action.name}</span>
          {#if action.count}<b>{action.count}</b>{/if}
          {#if action.pressed}<Check size={15} />{:else if action.shortcut}<kbd>{action.shortcut}</kbd>{/if}
        </button>
      {/each}
    </div>
  {/if}
</div>

<style>
  .more {
    position: relative;
    flex: none;
  }
  .icon {
    display: flex;
    width: 32px;
    height: var(--control-height);
    color: var(--ink);
  }
  .popup {
    position: absolute;
    top: calc(100% + 4px);
    right: 0;
    z-index: 35;
    display: flex;
    flex-direction: column;
    align-items: stretch;
    gap: 1px;
    padding: 5px;
    width: min(var(--popup-width, 242px), calc(100vw - 48px));
    max-height: calc(100dvh - 114px);
    overflow: auto;
    overscroll-behavior: contain;
    border: 1px solid var(--line);
    border-radius: calc(var(--radius) + 2px);
    background: var(--surface);
    box-shadow: 0 6px 28px rgb(0 0 0/16%);
    scrollbar-width: thin;
    text-align: left;
    color: var(--ink);
  }
  .popup.above {
    top: auto;
    bottom: calc(100% + 4px);
  }
  .popup button {
    flex: none;
    position: relative;
    justify-content: flex-start;
    min-height: 34px;
    gap: 9px;
    border-radius: var(--radius);
    padding: 5px 8px;
    font-size: 13px;
    outline-offset: -2px;
  }
  .popup .separated {
    margin-top: 9px;
  }
  .popup .separated::before {
    content: '';
    position: absolute;
    inset: -5px 7px auto;
    height: 1px;
    background: var(--line);
  }
  .popup button:hover:enabled {
    background: var(--hover);
  }
  button[aria-pressed='true'],
  button[aria-expanded='true'] {
    background: var(--tint);
    color: var(--accent);
  }
  .popup span {
    flex: 1;
    text-align: left;
  }
  .popup kbd {
    font: inherit;
    font-size: 11px;
    color: var(--muted);
  }
  .popup b {
    font-size: 11px;
    color: var(--accent);
  }
  @media (pointer: coarse) {
    .popup button {
      min-height: 40px;
    }
  }
</style>
