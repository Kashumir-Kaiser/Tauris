<script lang="ts">
  import NoteList from './editor/NoteList.svelte'
  let { onopen, version }: { onopen: (id: string, blockId?: string) => void; version: number } = $props()
</script>

<NoteList {version} {onopen} />
