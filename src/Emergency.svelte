<script lang="ts">
  import { onMount } from 'svelte'
  import { call, native } from './api'
  import { History } from './icons'
  import Recovery from './Recovery.svelte'
  let info = $state<{ error: string; path: string; backups: string[] }>()
  let failure = $state('')
  let preserved = $state('')
  onMount(() => {
    void call('emergency_status')
      .then((result) => (info = result))
      .catch((error) => (failure = String(error)))
  })
</script>

<main>
  <div>
    <h1><History size={22} /> Workspace recovery</h1>
    {#if preserved}
      <h2>Recovery complete</h2>
      <p>
        Restart Tauris to open the recovered workspace. Local MCP access and desktop sync are off. The cloud
        plugin stays available.
      </p>
      <p>The previous database files are saved in <code>{preserved}</code>.</p>
      {#if native}
        <button class="primary" onclick={() => call('quit_app')}>Quit Tauris</button>
      {:else}
        <p>Stop the browser server and start it again.</p>
      {/if}
    {:else if info}
      <p>Tauris paused editing, reminders, local MCP access and desktop sync to protect your data.</p>
      <p role="alert">{info.error}</p>
      <p>Choose a point in time or verify a backup before restoring. The original files will be kept.</p>
      <Recovery emergency={true} backups={info.backups} restored={(path) => (preserved = path)} />
      <p>
        To recover from another drive, copy the dated backup folder into <code>{info.path}/backups</code> and restart
        Tauris.
      </p>
    {:else}
      <p role="status">{failure || 'Finding recovery points…'}</p>
    {/if}
  </div>
</main>

<style>
  main {
    height: 100dvh;
    overflow: auto;
    background: var(--bg);
    color: var(--ink);
  }
  main > div {
    max-width: 800px;
    margin: auto;
    padding: clamp(20px, 6vw, 72px) 20px;
  }
  h1 {
    font-size: var(--page-title);
    display: flex;
    align-items: center;
    gap: 10px;
  }
  h2 {
    font-size: 16px;
  }
  p {
    color: var(--muted);
    font-size: 14px;
    line-height: 1.6;
    overflow-wrap: anywhere;
  }
  p[role='alert'] {
    color: var(--danger);
  }
  code {
    user-select: text;
  }
</style>
