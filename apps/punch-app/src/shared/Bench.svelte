<script lang="ts">
  // A plain page to try the core with, on every system. It is not a design and
  // does not have the screens of the mockups. Nobody should be given it.
  import { onMount } from 'svelte'
  import * as api from './api.ts'
  import { connection, isOver, size, visible } from './format.ts'
  import { Punch } from './state.svelte.ts'
  import type { Session, SharedPort, Target, ThisDevice } from './types.ts'

  const punch = new Punch()
  let code = $state('')
  let target = $state('')
  let port = $state(8080)
  let words = $state<Record<string, string>>({})
  let offers = $state<Record<string, SharedPort[]>>({})
  let here = $state<ThisDevice>()
  let said = $state('')

  /** Shows whatever goes wrong. */
  const run = (work: () => Promise<unknown>) => async () => {
    said = ''
    try {
      await work()
    } catch (it) {
      said = api.problem(it).message
    }
  }
  const to = (): Target => (target ? { with: 'device', id: target } : { with: 'code' })

  onMount(run(async () => {
    await punch.start()
    here = await api.thisDevice()
  }))

  async function send() {
    await api.send(punch.picked.map((it) => it.id), to())
    punch.picked = []
  }

  function about(it: Session) {
    const state = it.state
    if (state.is === 'code' || state.is === 'lost') return `${state.is}: ${state.code}`
    if (state.is === 'failed') return `failed: ${state.error.message}`
    return state.is
  }
</script>

<main class={{ dragging: punch.dragging }}>
  <h1>Punch test page</h1>
  <p class="note">
    Not the design. {here ? `This is ${visible(here.name)}.` : ''}
    {punch.online ? 'Paired devices can reach it.' : 'Paired devices cannot reach it.'}
    {punch.questions.length ? 'A question is open.' : ''}
  </p>
  {#if said}<p role="alert" class="warn">{said}</p>{/if}
  {#each punch.problems as it}<p role="alert" class="warn">{it.message}</p>{/each}

  <section>
    <label>To
      <select bind:value={target}>
        <option value="">Someone with a code</option>
        {#each punch.devices as it}<option value={it.id}>{visible(it.name)}</option>{/each}
      </select>
    </label>
    <button onclick={run(async () => punch.picked.push(...(await api.chooseFiles())))}>Choose files</button>
    {#each punch.picked as it}<p class="name">{visible(it.file.name)}, {size(it.file.size)}</p>{/each}
    <button class="main" disabled={!punch.picked.length} onclick={run(send)}>Send</button>
    <button onclick={run(() => api.chat(to()))}>Chat</button>
    <label>Port <input type="number" min="1" max="65535" bind:value={port} /></label>
    <button onclick={run(() => api.sharePort({ port, protocol: 'tcp', to: to() }))}>Share port</button>
  </section>

  <form onsubmit={(event) => { event.preventDefault(); void run(() => api.openCode(code))() }}>
    <label>Code <input bind:value={code} autocomplete="off" spellcheck="false" maxlength="14" /></label>
    <button class="main">Open code</button>
    <button type="button" onclick={run(api.pair)}>Pair a device</button>
  </form>

  {#each punch.sessions.toReversed() as it (it.id)}
    <section>
      <h2>{it.kind.replace('_', ' ')}</h2>
      <p class="name">{it.peer ? visible(it.peer.name) : ''} {about(it)} {connection(it)} {it.end ?? ''}</p>
      {#if it.progress}
        <progress value={it.progress.done} max={it.progress.total}></progress>
        <p>{size(it.progress.done)} of {size(it.progress.total)}</p>
      {/if}
      {#if it.port}<p class="name">{visible(it.port.name)} {it.port.port}, here {it.port.local_port ?? '-'}, {it.streams} connections</p>{/if}
      {#each it.saved as name, index}
        <p class="name">Saved: {visible(name)}
          <button onclick={run(() => api.showSaved(it.id, index))}>Show</button></p>
      {/each}
      {#each punch.messages[it.id] ?? [] as message}<p class="name">{message.mine ? 'You' : 'Other'}: {message.text}</p>{/each}
      {#if it.kind === 'chat' && it.state.is === 'running'}
        <form onsubmit={(event) => { event.preventDefault(); void run(async () => { await api.say(it.id, words[it.id] ?? ''); words[it.id] = '' })() }}>
          <input aria-label="Message" bind:value={words[it.id]} /><button>Say</button>
        </form>
      {/if}
      {#if isOver(it)}
        <button onclick={run(() => api.dismiss(it.id))}>Dismiss</button>
      {:else}
        <button class="warn" onclick={run(() => api.stop(it.id))}>Stop</button>
      {/if}
    </section>
  {/each}

  {#each punch.devices as it (it.id)}
    <section>
      <h2 class="name">{visible(it.name)}</h2>
      <p>{it.platform}. May: {it.permissions.join(', ') || 'nothing'}</p>
      <button onclick={run(() => api.askPermissions(it.id))}>Permissions</button>
      <button onclick={run(async () => (offers[it.id] = (await api.look(it.id)).ports))}>Ports there</button>
      <button onclick={run(() => api.openTerminal(it.id))}>Terminal</button>
      <button class="warn" onclick={run(() => api.askRemove(it.id))}>Remove</button>
      {#each offers[it.id] ?? [] as offer}
        <button onclick={run(() => api.usePort(it.id, offer))}>Use {visible(offer.name)} {offer.port}</button>
      {/each}
    </section>
  {/each}

  {#if here?.can_host}
    <section>
      <p>Terminals of this computer: {here.hosting ? 'on' : 'off'}</p>
      <button onclick={run(async () => { await (here?.hosting ? api.stopHosting() : api.askHosting()); here = await api.thisDevice() })}>
        {here.hosting ? 'Turn off' : 'Turn on'}
      </button>
    </section>
  {/if}
</main>

<style>
  main { display: grid; gap: 1rem; max-width: 60rem; padding: max(1rem, env(safe-area-inset-top)) 1rem 1rem; }
  main.dragging { outline: 2px dashed var(--text); outline-offset: -4px; }
  section, form { display: flex; flex-wrap: wrap; gap: 0.5rem 0.75rem; align-items: center; border-top: 1px solid var(--line); padding-top: 0.75rem; }
  section > p, section > h2 { flex-basis: 100%; }
</style>
