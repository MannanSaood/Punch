<script lang="ts">
  // A name for a port of a paired device that somebody opens often. It gives no
  // access: the other device decides again each time.
  import * as api from '../shared/api.ts'
  import { isOver, visible } from '../shared/format.ts'
  import type { SavedPort, Session } from '../shared/types.ts'
  import { run, ui } from './app.svelte.ts'
  import More from './More.svelte'
  import { say } from './text.ts'

  let { session }: { session: Session } = $props()

  let name = $state('')
  /** Nothing until it is known. */
  let kept = $state<SavedPort | null>()

  const find = () =>
    run(async () => {
      const all = (await api.settings()).saved_ports
      kept = all.find((it) => it.device === session.peer?.id && it.port === session.port?.port) ?? null
    })
  $effect(() => void find())

  async function keep(event: Event) {
    event.preventDefault()
    if (!name.trim()) return
    await run(() => api.savePort(session.id, name))
    // Not `find`, which would take away what went wrong.
    if (!ui.problem) await find()
  }
  async function forget() {
    const id = kept?.id
    if (!id) return
    await run(() => api.forgetPort(id))
    if (!ui.problem) await find()
  }
</script>

{#if kept}
  <div class="kept">
    <p class="n t2" role="status">{say.ports.kept(visible(kept.name))}</p>
    <button class="btn s" onclick={forget}>{say.ports.forget}</button>
  </div>
{:else if kept === null && !isOver(session)}
  <More title={say.ports.often}>
    <form class="stack near" onsubmit={keep}>
      <input class="field" bind:value={name} maxlength="64" autocomplete="off" autocapitalize="sentences" enterkeyhint="done" aria-label={say.ports.name} placeholder={say.ports.example} />
      <button class="btn" disabled={!name.trim()}>{say.save}</button>
    </form>
    <p>{say.ports.oftenNote(visible(session.peer?.name ?? ''))}</p>
  </More>
{/if}

<style>
  .kept { display: grid; gap: 10px; justify-items: start; }
</style>
