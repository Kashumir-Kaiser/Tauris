<script lang="ts">
  import Maximize2 from '@lucide/svelte/icons/maximize-2'
  import X from '@lucide/svelte/icons/x'
  import Plus from '@lucide/svelte/icons/plus'
  import Minus from '@lucide/svelte/icons/minus'
  let { src, title, small = false }: { src: string; title: string; small?: boolean } = $props()
  let dialog = $state<HTMLDialogElement>()
  let zoom = $state(100)
  let failed = $state(false)
  let open = $state(false)
  function enlarge() {
    open = true
    zoom = 100
    dialog?.showModal()
  }
</script>

{#if failed || !src}
  <small>Image unavailable · {title}</small>
{:else}
  <button class={['thumbnail',{small}]} aria-label={'Enlarge ' + title} onclick={enlarge}>
    <img loading="lazy" {src} alt={title} onerror={() => (failed = true)} />
    <span><Maximize2 size={16} /></span>
  </button>
  <dialog bind:this={dialog} onclose={() => (open = false)} aria-label={title}>
    {#if open}
      <div class="bar">
        <strong class="ellipsis grow">{title}</strong>
        <button aria-label="Zoom out" disabled={zoom <= 100} onclick={() => (zoom -= 50)}>
          <Minus size={20} />
        </button>
        <small>{zoom}%</small>
        <button aria-label="Zoom in" disabled={zoom >= 400} onclick={() => (zoom += 50)}>
          <Plus size={20} />
        </button>
        <button aria-label="Close picture" onclick={() => dialog?.close()}><X size={22} /></button>
      </div>
      <div class="scroller"><img {src} alt={title} style:width={zoom + '%'} /></div>
    {/if}
  </dialog>
{/if}

<style>
  .thumbnail {
    position: relative;
    display: flex;
    width: 100%;
    border: 1px solid var(--line);
    background: white;
    overflow: hidden;
  }
  .thumbnail img {
    max-width: 100%;
    max-height: 55vh;
    display: block;
    object-fit: contain;
  }
  .thumbnail.small {
    max-width: 132px;
  }
  .thumbnail.small img {
    max-height: 96px;
  }
  .thumbnail span {
    position: absolute;
    bottom: 8px;
    right: 8px;
    display: grid;
    place-items: center;
    width: 34px;
    height: 34px;
    border: 1px solid var(--line);
    border-radius: 8px;
    color: var(--accent);
    background: var(--surface);
  }
  dialog {
    width: 100%;
    height: 100%;
    max-width: 100%;
    max-height: 100%;
    border-radius: 0;
  }
  dialog[open] {
    display: flex;
    flex-direction: column;
  }
  .scroller {
    display: flex;
    align-items: safe center;
    min-height: 0;
    overflow: auto;
  }
  .scroller img {
    display: block;
    flex-shrink: 0;
    background: #fff;
  }
</style>
