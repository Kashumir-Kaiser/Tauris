<script lang="ts">
  import type { Deadline } from '../api'
  import type { ProjectData, Item } from '../project'
  import { ArrowRight, CalendarDays, FileText, MessageSquareText, Plus, Table2 } from '../icons'
  import Pin from '@lucide/svelte/icons/pin'
  import { keyOf, type Place } from './items'
  import ItemRow from './ItemRow.svelte'

  let {
    data,
    place,
    go,
    create,
    onstatus
  }: {
    data: ProjectData
    place: Place
    go: (view: 'workspace' | 'issues' | 'library' | 'map', filter?: string) => void
    create: (mode: 'document' | 'sheet' | 'deadline' | 'existing') => void
    onstatus: (d: Deadline, status: Deadline['status']) => void
  } = $props()
  const projectId = $derived(data.project.id)
  const pinned = $derived(data.items.filter((item) => item.pinned))
  const upcoming = $derived(
    data.items
      .filter((item) => item.kind === 'deadline' && item.status === 'open')
      .sort((a, b) => (a.due_local || '').localeCompare(b.due_local || ''))
  )
  const recent = $derived.by(() => {
    const linked = new Set(data.items.filter((i) => i.kind === 'deadline').map((i) => i.id))
    return data.items
      .filter(
        (item) =>
          !item.pinned &&
          item.kind !== 'deadline' &&
          item.kind !== 'issue' &&
          !(item.kind === 'document' && linked.has(item.id))
      )
      .sort((a, b) => (b.updated_at || '').localeCompare(a.updated_at || ''))
      .slice(0, 6)
  })
  const issues = $derived(data.items.filter((i) => i.kind === 'issue' && i.status !== 'resolved'))
</script>

<div class="overview">
  <div class="shortcuts">
    <button onclick={() => create('document')}><FileText size={16} />New document</button>
    <button onclick={() => create('sheet')}><Table2 size={16} />New sheet</button>
    <button onclick={() => create('deadline')}><CalendarDays size={16} />Add deadline</button>
    <button onclick={() => create('existing')}><Plus size={16} />Add existing</button>
  </div>
  <div class="columns">
    <div>
      <section>
        <div class="title">
          <h2><Pin size={16} />Pinned</h2>
          {#if pinned.length > 5}<button onclick={() => go('workspace', 'pinned')}>
              All pinned <ArrowRight size={13} />
            </button>{/if}
        </div>
        {#each pinned.slice(0, 5) as item (keyOf(item))}
          <ItemRow {item} {projectId} {place} />
        {:else}
          <p>Pin items from Workspace or Map to keep them here.</p>
        {/each}
      </section>
      <section>
        <div class="title">
          <h2>Recent work</h2>
          <button onclick={() => go('workspace')}>Workspace <ArrowRight size={13} /></button>
        </div>
        {#each recent as item (keyOf(item))}
          <ItemRow {item} {projectId} {place} />
        {:else}
          <p>Documents, sheets and research will appear here.</p>
        {/each}
      </section>
    </div>
    <div class="side">
      <section>
        <div class="title">
          <h2><CalendarDays size={17} />Deadlines</h2>
          <button onclick={() => go('workspace', 'deadline')}>View all <ArrowRight size={13} /></button>
        </div>
        {#each upcoming.slice(0, 5) as item (item.id)}
          <ItemRow {item} {projectId} {place} {onstatus} />
        {:else}<p>No open deadlines.</p>{/each}
      </section>
      <section>
        <div class="title">
          <h2><MessageSquareText size={17} />Unresolved issues</h2>
          <button onclick={() => go('issues')}>View all <ArrowRight size={13} /></button>
        </div>
        {#each issues.slice(0, 4) as item (item.id)}
          <ItemRow {item} {projectId} {place} />
        {:else}<p>No open issues. Flag a passage or cell range while you work.</p>{/each}
      </section>
    </div>
  </div>
</div>

<style>
  .overview {
    container-type: inline-size;
  }
  .shortcuts,
  .shortcuts button,
  .title,
  h2 {
    display: flex;
    align-items: center;
  }
  .shortcuts {
    flex-wrap: wrap;
    gap: 7px;
    margin-bottom: 16px;
  }
  .shortcuts button {
    padding: 5px 11px;
    min-height: var(--control-height);
    border-radius: var(--radius);
    gap: 7px;
    background: var(--surface);
    border: 1px solid var(--line);
    font-size: 13px;
    font-weight: 540;
    color: var(--accent);
  }
  .shortcuts button:hover {
    background: var(--tint);
    border-color: var(--control-border);
  }
  .columns {
    display: grid;
    grid-template-columns: minmax(0, 1.12fr) minmax(0, 1fr);
    gap: clamp(18px, 2.8cqw, 36px);
  }
  .title {
    gap: 10px;
    justify-content: space-between;
    padding-bottom: 5px;
    min-height: 32px;
    border-bottom: 1px solid var(--line);
  }
  h2 {
    letter-spacing: -0.03em;
    font-size: 15px;
    color: var(--heading);
    gap: 7px;
    font-weight: 600;
  }
  .title button {
    font-size: 12px;
    color: var(--accent);
    font-weight: 550;
    padding: 5px;
    border-radius: 6px;
  }
  .title button:hover {
    background: var(--hover);
  }
  section + section {
    margin-top: 17px;
  }
  p {
    color: var(--muted);
    padding: 12px 0;
    font-size: 13px;
  }
  @container (max-width:675px) {
    .columns {
      grid-template-columns: minmax(0, 1fr);
    }
    .side {
      grid-row: 1;
    }
  }
  @container (max-width:530px) {
    .shortcuts {
      display: grid;
      grid-template-columns: 1fr 1fr;
    }
    .shortcuts button {
      font-size: 12px;
      padding: 5px 7px;
      gap: 5px;
    }
  }
</style>
