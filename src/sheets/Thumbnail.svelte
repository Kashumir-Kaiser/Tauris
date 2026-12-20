<script lang="ts">
  import ImageOff from '@lucide/svelte/icons/image-off'
  import { acquirePicture, type PictureRef } from './pictures'

  let { image }: { image: PictureRef } = $props()
  let source = $state<string>(),
    failed = $state(false)
  $effect(() => {
    const picture = acquirePicture(image.id)
    let current = true
    source = undefined
    failed = false
    void picture.url.then(
      (url) => {
        if (current) source = url
      },
      () => {
        if (current) failed = true
      }
    )
    return () => {
      current = false
      picture.release()
    }
  })
</script>

{#if failed}
  <ImageOff size={15} role="img" aria-label="Picture unavailable" />
{:else if source}
  <img src={source} alt={image.name} decoding="async" draggable="false" onerror={() => (failed = true)} />
{/if}

<style>
  img {
    display: block;
    max-width: 100%;
    max-height: 100%;
    object-fit: contain;
    pointer-events: none;
  }
</style>
