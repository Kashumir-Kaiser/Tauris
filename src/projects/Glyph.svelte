<script lang="ts">
  import type { Kind } from '../project'
  import { icons, colors } from './items'
  let { kind, size = 17 }: { kind: Kind; size?: number } = $props()
  const Icon = $derived(icons[kind])
</script>

<span class="glyph" style:--tone={colors[kind]} style:--size={size + 'px'} aria-hidden="true">
  <Icon {size} />
</span>

<style>
  .glyph {
    width: calc(var(--size) + 11px);
    height: calc(var(--size) + 11px);
    display: inline-grid;
    place-items: center;
    flex: none;
    border-radius: var(--radius);
    color: var(--tone);
    background: color-mix(in srgb, var(--tone) 10%, var(--surface));
  }
</style>
