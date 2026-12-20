<script lang="ts">
  import NoteList from './editor/NoteList.svelte'
  let { onopen, version }: { onopen: (id: string, noteId?: string) => void; version: number } = $props()
</script>

<NoteList {version} onopen={(id) => onopen(id)} />
