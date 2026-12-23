<script lang="ts">
  import { entityVersion } from './changes'
  import { navigate, type Kind } from '../project'
  import { splitMentions, getTags, type Entity } from './model'
  let { text, kind, id, entities }: { text: string; kind?: Kind; id?: string; entities?: Entity[] } = $props()
  let tags = $state.raw<Entity[]>([])
  $effect(() => {
    void $entityVersion
    let stale = false
    tags = []
    if (kind && id && !entities && /[$@]/.test(text)) {
      getTags(kind, id)
        .then((rows) => {
          if (!stale) tags = rows
        })
        .catch(() => {})
    }
    return () => {
      stale = true
    }
  })
  const parts = $derived(splitMentions(text, entities ?? tags))
</script>

{#each parts as part}{#if part.entity}<button
      type="button"
      title={part.entity.name}
      onclick={() => navigate('entity', part.entity!.id)}
    >
      {part.text}
    </button>{:else}{part.text}{/if}{/each}

<style>
  button {
    display: inline;
    color: var(--accent);
    font: inherit;
    text-decoration: underline;
    text-underline-offset: 3px;
    text-decoration-color: var(--control-border);
    overflow-wrap: anywhere;
  }
  button:hover {
    background: var(--tint);
    text-decoration-color: currentColor;
  }
</style>
