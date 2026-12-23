<script lang="ts">
  import { onMount, type Snippet } from 'svelte'
  import { X } from './icons'
  let { title, close, children }: { title: string; close: () => void; children: Snippet } = $props()
  let dialog: HTMLDialogElement
  onMount(() => {
    const node = dialog
    const opener = document.activeElement
    node.showModal()
    node.querySelector('input')?.focus()
    return () => {
      node.close()
      // Some browsers detach the dialog before restoring focus.
      if (opener instanceof HTMLElement && opener.isConnected && document.activeElement === document.body)
        opener.focus({ preventScroll: true })
    }
  })
</script>

<dialog
  bind:this={dialog}
  aria-label={title}
  oncancel={(e) => {
    e.preventDefault()
    close()
  }}
>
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
    border-radius: 11px;
    background: var(--surface);
    color: var(--ink);
    width: min(calc(100% - 24px), 475px);
    padding: 16px 20px 20px;
    max-height: min(90dvh, calc(100dvh - 24px));
    box-shadow: 0 8px 36px #12201933;
  }
  dialog::backdrop {
    background: var(--backdrop);
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-bottom: 12px;
  }
  h2 {
    font-size: 17px;
    font-weight: 610;
    letter-spacing: -0.04em;
  }
</style>
