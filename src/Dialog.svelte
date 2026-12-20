<script lang="ts">
  import { onMount, type Snippet } from 'svelte'
  import { X } from './icons'
  let { title, close, children }: { title: string; close: () => void; children: Snippet } = $props()
  let dialog: HTMLDialogElement
  onMount(() => {
    const node = dialog
    node.showModal()
    node.querySelector('input')?.focus()
    return () => node.close()
  })
</script>

<dialog bind:this={dialog} aria-label={title} oncancel={close}>
  <header>
    <h2>{title}</h2>
    <button class="icon" onclick={close} aria-label="Close"><X size={18} /></button>
  </header>
  {@render children()}
</dialog>

<style>
  dialog {
    margin: auto;
    border: 1px solid var(--line);
    border-radius: 18px;
    background: var(--surface);
    color: var(--ink);
    width: min(calc(100% - 24px), 475px);
    padding: 22px 24px 26px;
    max-height: 80dvh;
    box-shadow: 0 15px 80px #142d242e;
  }
  dialog::backdrop {
    background: var(--backdrop);
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-bottom: 16px;
  }
  h2 {
    font-size: 19px;
    font-weight: 610;
    letter-spacing: -0.04em;
  }
</style>
