<script lang="ts">
  import { onMount, untrack } from 'svelte'
  import { fromAction } from 'svelte/attachments'
  import { Bell, Plus, X } from './icons'
  import { call, type Deadline, type Project, type Reminder } from './api'
  import { toInstant } from './calendar/dates'
  import { mentions } from './entities/mentions'
  import './calendar/forms.css'

  let {
    deadline,
    draft,
    followup,
    date,
    project,
    projects,
    onclose,
    onsaved
  }: {
    deadline?: Deadline
    draft?: Deadline
    followup?: { title: string; description?: string }
    date: string
    project?: string
    projects: Project[]
    onclose: () => void
    onsaved: (deadline: Deadline) => void
  } = $props()

  const initial = untrack(() => ({
    old: deadline,
    followup,
    draft,
    due: deadline?.due_local ?? date,
    project:
      deadline?.project ||
      draft?.project ||
      project ||
      projects.find((p) => p.id === 'personal')?.name ||
      'Personal'
  }))
  const localZone = Intl.DateTimeFormat().resolvedOptions().timeZone
  const zones: string[] = Intl.supportedValuesOf?.('timeZone') || []
  const presets = [0, 15, 30, 60, 120, 180, 360, 720, 1440, 2880, 4320, 10080]
  let dialog: HTMLDialogElement
  let name: HTMLInputElement
  let title = $state(initial.old?.title || initial.draft?.title || initial.followup?.title || '')
  let due = $state(initial.due.slice(0, 10))
  let time = $state(initial.due.slice(11, 16))
  let timezone = $state(initial.old?.timezone || localZone)
  let chosen = $state(initial.project)
  let priority = $state(initial.old?.priority || 'normal')
  let description = $state(initial.old?.description || initial.followup?.description || '')
  let target = $state<number | undefined>(initial.old?.word_target || initial.draft?.word_target || undefined)
  let reminders = $state<Reminder[]>(initial.old?.reminders || defaults(!!initial.due.slice(11)))
  let custom = $state(!!initial.old)
  let adding = $state('')
  let offset = $state<number | undefined>(30)
  let absolute = $state('')
  let error = $state('')
  let saving = $state(false)
  let dirty = $state(false)
  let confirmClose = $state(false)

  onMount(() => {
    const el = dialog
    el.showModal()
    name.focus()
    return () => el.close()
  })

  function defaults(timed: boolean): Reminder[] {
    return [{ before_minutes: 1440 }, { before_minutes: timed ? 120 : 0 }]
  }

  function offsetText(before: number) {
    if (before === 0) return time ? 'At deadline' : 'Due day, 09:00'
    if (before % 1440 === 0) return before / 1440 + (before === 1440 ? ' day before' : ' days before')
    if (before % 60 === 0) return before / 60 + (before === 60 ? ' hour before' : ' hours before')
    return before + ' min before'
  }

  function label(reminder: Reminder) {
    return 'at' in reminder
      ? new Date(reminder.at).toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' })
      : offsetText(reminder.before_minutes)
  }

  function hasOffset(minutes: number) {
    return reminders.some((rule) => 'before_minutes' in rule && rule.before_minutes === minutes)
  }

  function chooseReminder(value: string) {
    error = ''
    if (value === 'relative' || value === 'absolute' || !value) {
      adding = value
      return
    }
    adding = ''
    custom = true
    dirty = true
    reminders.push({ before_minutes: Number(value) })
  }

  function addReminder() {
    try {
      if (adding === 'absolute') {
        const at = toInstant(absolute)
        if (reminders.some((rule) => 'at' in rule && +new Date(rule.at) === +new Date(at))) {
          throw new Error('That reminder is already set.')
        }
        reminders.push({ at })
      } else {
        if (offset == null || !Number.isInteger(offset) || offset < 0) {
          throw new Error('Enter a whole number of minutes before the deadline.')
        }
        if (hasOffset(offset)) throw new Error('That reminder is already set.')
        reminders.push({ before_minutes: offset })
      }
      custom = true
      dirty = true
      adding = ''
      absolute = ''
      error = ''
      return true
    } catch (problem) {
      error = String(problem)
      return false
    }
  }

  function close() {
    if (saving) return
    if (dirty && !confirmClose) confirmClose = true
    else onclose()
  }

  async function save(event: SubmitEvent) {
    event.preventDefault()
    if (saving) return
    if (!title.trim()) {
      error = 'Enter a title.'
      name.focus()
      return
    }
    if (adding && !addReminder()) return
    const args = {
      document_id: initial.draft?.id,
      title: title.trim(),
      due_local: due + (time ? 'T' + time : ''),
      timezone: timezone.trim(),
      project: chosen,
      priority,
      word_target: target ?? 0,
      description: description.trim(),
      reminders: $state.snapshot(reminders)
    }
    saving = true
    error = ''
    try {
      const old = initial.old
      const saved = old
        ? await call<Deadline>('update_deadline', { ...args, id: old.id, revision: old.revision })
        : await call<Deadline>('create_deadline', args)
      onsaved(saved)
    } catch (problem) {
      error = String(problem)
      saving = false
    }
  }
</script>

<dialog
  class="calendar-dialog"
  bind:this={dialog}
  aria-labelledby="deadline-form-title"
  oncancel={(e) => {
    e.preventDefault()
    close()
  }}
>
  <form
    onsubmit={save}
    oninput={() => {
      dirty = true
      confirmClose = false
    }}
  >
    <header>
      <h2 id="deadline-form-title">
        {initial.old ? 'Edit deadline' : initial.draft ? 'Add deadline to document' : 'New deadline'}
      </h2>
      <button type="button" class="icon" aria-label="Close" onclick={close}><X size={17} /></button>
    </header>
    <div class="fields">
      <input
        class="title"
        {@attach fromAction(mentions)}
        readonly={!!initial.draft}
        aria-label="Deadline title"
        placeholder="Deadline title"
        required
        bind:this={name}
        bind:value={title}
      />
      <div class="pair">
        <label>
          Due date<input type="date" required bind:value={due} min="0001-01-01" max="9999-12-31" />
        </label>
        <div>
          <label for="deadline-time">Time · optional</label>
          <div class="inline time">
            <input
              id="deadline-time"
              type="time"
              value={time}
              oninput={(e) => {
                time = e.currentTarget.value
                if (!custom) reminders = defaults(!!time)
              }}
            />
            {#if time}
              <button
                type="button"
                class="icon"
                aria-label="Clear time"
                title="Clear time"
                onclick={() => {
                  time = ''
                  if (!custom) reminders = defaults(false)
                  dirty = true
                }}
              >
                <X size={14} />
              </button>
            {/if}
          </div>
        </div>
      </div>
      <div class="pair">
        <label>
          Project
          <select disabled={!!initial.draft} bind:value={chosen}>
            {#if !projects.some((p) => p.name === initial.project)}<option>{initial.project}</option>{/if}
            {#each projects as p (p.id)}<option value={p.name}>{p.name}</option>{/each}
          </select>
        </label>
        <label>
          Time zone
          <input list="iana-zones" required bind:value={timezone} autocomplete="off" />
          <datalist id="iana-zones">
            <option value="UTC"></option>
            {#each zones as zone}<option value={zone}></option>{/each}
          </datalist>
        </label>
      </div>
      <div class="pair">
        <label>
          Priority
          <select bind:value={priority}>
            <option value="normal">Normal</option><option value="high">High</option><option value="low">
              Low
            </option>
          </select>
        </label>
        <label>
          Word target<input
            readonly={!!initial.draft}
            type="number"
            min="0"
            step="1"
            placeholder="No target"
            bind:value={target}
          />
        </label>
      </div>
      <fieldset>
        <legend><span class="inline"><Bell size={14} />Reminders</span></legend>
        <div class="rules">
          {#each reminders as rule, i}
            <button
              type="button"
              class="chip"
              title={'Remove ' + label(rule)}
              aria-label={'Remove reminder ' + label(rule)}
              onclick={() => {
                custom = dirty = true
                reminders.splice(i, 1)
              }}
            >
              {label(rule)}
              <X size={12} />
            </button>
          {/each}
          {#if reminders.length < 64}
            <div class="picker">
              <Plus size={13} /> Add reminder
              <select
                aria-label="Add reminder"
                value=""
                onchange={(e) => {
                  chooseReminder(e.currentTarget.value)
                  e.currentTarget.value = ''
                }}
              >
                <option value="">Add reminder</option>
                {#each presets as n}<option value={String(n)} disabled={hasOffset(n)}>
                    {offsetText(n)}
                  </option>{/each}
                <option value="relative">Custom minutes before…</option>
                <option value="absolute">Specific date and time…</option>
              </select>
            </div>
          {/if}
        </div>
        {#if adding}
          <div class="inline add-rule">
            {#if adding === 'absolute'}
              <input
                type="datetime-local"
                aria-label="Reminder in local time"
                required
                bind:value={absolute}
              />
            {:else}
              <input type="number" min="0" required aria-label="Minutes before" bind:value={offset} />
              <small>minutes before</small>
            {/if}
            <button type="button" class="secondary" onclick={addReminder}>Add</button>
            <button
              type="button"
              class="icon"
              aria-label="Cancel reminder"
              onclick={() => {
                adding = ''
                error = ''
              }}
            >
              <X size={14} />
            </button>
          </div>
        {/if}
        {#if !time && reminders.some((r) => 'before_minutes' in r)}
          <small>Reminders count back from 09:00 on the due date.</small>
        {/if}
        {#if adding === 'absolute' || reminders.some((r) => 'at' in r)}
          <small>Fixed reminders use {localZone} and stay in place if the deadline moves.</small>
        {/if}
      </fieldset>
      <label>
        Description<textarea
          {@attach fromAction(mentions)}
          rows="2"
          placeholder="Requirements, context or a brief…"
          bind:value={description}></textarea>
      </label>
    </div>
    {#if error}<p class="problem" role="alert">{error}</p>{/if}
    <footer>
      {#if confirmClose}
        <span class="warning">Discard changes?</span>
        <button type="button" class="quiet danger" onclick={onclose}>Discard</button>
        <button type="button" class="secondary" onclick={() => (confirmClose = false)}>Keep editing</button>
      {:else}
        <button type="button" class="quiet" disabled={saving} onclick={close}>Cancel</button>
        <button class="primary" disabled={saving}>
          {saving ? 'Saving…' : initial.old ? 'Save changes' : 'Create deadline'}
        </button>
      {/if}
    </footer>
  </form>
</dialog>

<style>
  .calendar-dialog input.title {
    padding: 2px 0 8px;
    font-size: 17px;
    font-weight: 550;
    letter-spacing: -0.02em;
    border: 0;
    border-radius: 0;
    border-bottom: 1px solid var(--control-border);
  }
  .calendar-dialog input.title:focus {
    outline: 0;
    border-color: var(--accent);
    box-shadow: inset 0 -1px 0 var(--accent);
  }
  .time {
    margin-top: 4px;
  }
  fieldset {
    min-width: 0;
    border: 0;
    padding: 0;
    margin: 0;
  }
  legend {
    padding: 0;
    margin-bottom: 5px;
  }
  .rules {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }
  .chip,
  .picker {
    display: flex;
    align-items: center;
    gap: 5px;
    padding: 4px 8px;
    font-size: 12px;
    font-weight: 520;
    color: var(--accent);
    border-radius: var(--radius);
  }
  .chip {
    background: var(--tint);
  }
  .chip:hover {
    color: var(--danger);
    background: var(--surface);
    box-shadow: inset 0 0 0 1px currentColor;
  }
  .picker {
    position: relative;
  }
  .picker:hover {
    background: var(--hover);
  }
  .picker:focus-within {
    outline: 2px solid var(--accent);
  }
  .picker select {
    position: absolute;
    inset: 0;
    opacity: 0;
    height: 100%;
    min-height: 0;
    cursor: pointer;
  }
  .add-rule {
    margin-top: 10px;
    white-space: nowrap;
    flex-wrap: wrap;
  }
  .calendar-dialog fieldset > small {
    display: block;
    margin-top: 4px;
  }
  .add-rule input {
    flex: 1 1 72px;
  }
  .add-rule input[type='datetime-local'] {
    flex-basis: 200px;
  }
  .time input {
    min-width: 0;
  }
  .time {
    gap: 2px;
  }
  .time .icon {
    width: 24px;
  }
  .chip {
    max-width: 100%;
    overflow-wrap: anywhere;
  }
  .fields .pair > div {
    min-width: 0;
  }
</style>
