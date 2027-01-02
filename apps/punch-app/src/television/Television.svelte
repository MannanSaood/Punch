<script lang="ts">
  // Punch on a TV: paired devices show their screen on it, and it does nothing
  // else. All of it works with the arrows and the one button of a remote control.
  // What gives access is asked by the system, and never on this page.
  import { onMount, tick, untrack } from 'svelte'
  import { formOf } from '../shared/alive/body.ts'
  import Shape from '../shared/alive/Shape.svelte'
  import Wall from '../shared/alive/Wall.svelte'
  import * as api from '../shared/api.ts'
  import { isOver, visible } from '../shared/format.ts'
  import { drawing, here, loadHere, punch, run, ui, words } from '../mobile/app.svelte.ts'
  import Icon from '../mobile/Icon.svelte'
  import { pressed } from './remote.ts'

  let reach = $state<boolean>()
  let chosen = $state('')
  let busy = $state(false)

  const device = $derived(punch.devices.find((it) => it.id === chosen))
  const name = $derived(device ? visible(device.name) : '')
  const may = $derived(device?.permissions.includes('tv') ?? false)
  // There is only one at a time.
  const pairing = $derived(punch.sessions.find((it) => it.kind === 'pair' && it.state.is !== 'done'))
  const view = $derived(pairing ? (isOver(pairing) ? 'failed' : pairing.state.is === 'code' ? 'code' : 'pairing') : device ? 'device' : 'home')
  const ready = $derived(punch.devices.some((it) => it.permissions.includes('tv')))

  const loadReach = async () => (reach = (await api.reach()).on)
  onMount(() => {
    void run(() => punch.start())
    void loadHere()
    void run(loadReach)
  })

  /** One question of the system at a time. */
  const ask = (work: () => Promise<unknown>) =>
    run(async () => {
      busy = true
      try {
        await work()
      } finally {
        await Promise.all([punch.loadDevices(), loadReach()])
        busy = false
      }
    })
  const allow = (id: string) => api.askPermissions(id, ['tv'])
  const setReach = (on: boolean) => ask(() => api.setReach(on))

  // Once they know each other, Punch itself asks whether the other one may show
  // its screen. After a yes, one more question is open.
  const met = new Set<string>()
  let fresh = $state('')
  $effect(() => {
    for (const it of punch.sessions) {
      if (it.kind !== 'pair' || it.state.is !== 'done' || met.has(it.id)) continue
      met.add(it.id)
      fresh = it.peer?.id ?? ''
      void run(() => api.dismiss(it.id))
    }
  })
  $effect(() => {
    if (busy || !punch.devices.some((it) => it.id === fresh && it.permissions.includes('tv'))) return
    fresh = ''
    void untrack(() => ask(async () => (await loadReach()) || api.setReach(true)))
  })

  const pair = () => run(api.pair)
  const leave = () => {
    if (!pairing) chosen = ''
    else void run(() => (isOver(pairing) ? api.dismiss(pairing.id) : api.stop(pairing.id)))
  }
  const remove = () => ask(async () => ((await api.askRemove(chosen)) ? (chosen = '') : undefined))

  // "Back" on the remote control goes back in the history.
  let deeper = false
  $effect(() => {
    const inside = view !== 'home'
    if (inside === deeper) return
    deeper = inside
    if (inside) history.pushState({}, '')
    else history.back()
  })
  const back = () => {
    if (!deeper) return
    deeper = false
    untrack(leave)
  }

  // The remote control always is on something. Before the first key, that is the
  // first thing, also when the devices come a moment later.
  let used = false
  $effect(() => {
    void [view, punch.started, busy, punch.devices.length]
    // Not `:focus`, which nothing has while a question is in front of this.
    void tick().then(() => {
      if (!used || !document.activeElement?.matches('main button')) document.querySelector<HTMLElement>('main button:not(:disabled)')?.focus()
    })
  })
</script>

<svelte:window onkeydown={(event) => { used = true; pressed(event) }} onpopstate={back} />

{#snippet side(title: string, text: string)}
  <h1>{title}</h1>
  {#if text}<p class="note" role="status">{text}</p>{/if}
{/snippet}

<main>
  {#if punch.started}
    {#key view}
      <section class="who">
        {#if view === 'pairing' && pairing}
          <div class="wall"><Wall {...drawing(pairing)} /></div>
        {:else if view === 'failed'}
          <Shape is="cookie" look="soft" size={12}><Icon name="warn" size={64} weight={1.2} /></Shape>
        {:else if device}
          <Shape is={formOf(device.name)} look={may ? 'full' : 'soft'} size={12} alive><Icon name="devices" size={72} weight={1.2} /></Shape>
        {:else}
          <Shape is={here.form} size={12} alive><Icon name="cast" size={72} weight={1.2} /></Shape>
        {/if}
      </section>
      <section class="what">
        {#if view === 'code' && pairing?.state.is === 'code'}
          {@render side('Pair a device', 'On your computer, open Punch, then Devices and Pair. Type this code there:')}
          <p class="code">{pairing.state.code}</p>
          <button onclick={leave}>Cancel</button>
        {:else if view === 'pairing'}
          {@render side('Almost there', 'Compare the words on both screens.')}
          <button onclick={leave}>Cancel</button>
        {:else if view === 'failed' && pairing}
          {const [title, text] = $derived(pairing.state.is === 'failed' ? words(pairing.state.error) : ['Not paired', 'One of the two sides said no. Nothing was stored.'])}
          {@render side(title, text)}
          <button onclick={leave}>Close</button>
        {:else if device}
          {@render side(name, may ? 'May show its screen here at any time.' : 'May not show anything here.')}
          <div class="list">
            <button disabled={busy} onclick={() => ask(() => (may ? api.deny(chosen, 'tv') : allow(chosen)))}>{may ? 'Do not let it any more' : 'Let it show its screen'}</button>
            <button disabled={busy} onclick={remove}>Remove this device</button>
            <button onclick={leave}>Back</button>
          </div>
        {:else}
          {@render side(here.name || 'Punch', ready ? 'On your computer, open Punch, then Devices and "Show on a TV". It also works from another network.' : 'Show the screen of your computer here, also from another network.')}
          <div class="list">
            {#each punch.devices as it (it.id)}
              <button class="row" onclick={() => (chosen = it.id)}>
                <span class="name">{visible(it.name)}</span><span class="state">{it.permissions.includes('tv') ? 'May show its screen' : 'Off'}</span>
              </button>
            {/each}
            <button class="row" disabled={busy} onclick={pair}>Pair a device</button>
            {#if punch.devices.length && reach !== undefined}
              <button class="row" role="switch" aria-checked={reach} disabled={busy} onclick={() => setReach(!reach)}>
                <span>Reachable while Punch is closed</span><span class="state" aria-hidden="true">{reach ? 'On' : 'Off'}</span>
              </button>
            {/if}
          </div>
        {/if}
        {#if ui.problem}<p class="warn" role="alert">{ui.problem}</p>{/if}
      </section>
    {/key}
  {/if}
</main>

<style>
  /* A TV has about 960 x 540 of these, is far away, and some cut off the edges. */
  :global(html) { font-size: clamp(14px, 3.4vh, 40px); }
  :global(body) { overflow: hidden; }
  main { height: 100vh; padding: 5vh 6vw; display: grid; grid-template-columns: 2fr 3fr; gap: 6vw; --unit: 1rem; }
  section { min-width: 0; min-height: 0; display: flex; flex-direction: column; justify-content: center; animation: come 0.5s var(--glide) backwards; }
  .who { align-items: center; }
  .what { gap: 1rem; animation-delay: 0.06s; }
  @keyframes come { from { opacity: 0; transform: translateY(1rem); } }
  .wall { width: 100%; }
  h1 { font-size: 2rem; line-height: 1.15; overflow-wrap: anywhere; }
  .note { font-size: 1.0625rem; max-width: 28rem; }
  .code { font: 700 3.25rem/1.2 var(--mono); white-space: nowrap; }
  .list { display: grid; gap: 0.5rem; min-height: 0; overflow: auto; padding: 0.25rem; margin: 0 -0.25rem; }
  button { min-height: 3.25rem; padding: 0.5rem 1.5rem; border-radius: 1.625rem; font-size: 1.0625rem; text-align: left; justify-self: stretch; align-self: start; }
  .row { display: flex; align-items: center; justify-content: space-between; gap: 1.5rem; }
  .row .name { min-width: 0; }
  .state { flex: none; font-weight: 400; color: var(--text-2); }
  /* The one that the remote control is on. */
  button:focus { outline: none; background: var(--text); color: var(--bg); border-radius: 1rem; }
  button:focus .state { color: inherit; opacity: 0.75; }
  @media (prefers-reduced-motion: reduce) { section { animation: none; } }
  @media (forced-colors: active) { button:focus { outline: 4px solid Highlight; } }
</style>
