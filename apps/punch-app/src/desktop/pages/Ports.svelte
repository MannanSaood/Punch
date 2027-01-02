<script lang="ts">
  import { onMount, untrack } from 'svelte'
  import { askPermissions, forgetPort, openSaved, problem, services, settings, sharePort, usePort } from '../../shared/api.ts'
  import { visible } from '../../shared/format.ts'
  import type { Protocol, SavedPort, Service } from '../../shared/types.ts'
  import Back from '../Back.svelte'
  import { useDesk } from '../desk.svelte.ts'
  import DeviceShape from '../DeviceShape.svelte'
  import HaveCode from '../HaveCode.svelte'
  import Icon from '../Icon.svelte'
  import Name from '../Name.svelte'
  import Recipients from '../Recipients.svelte'
  import { portName, protocols, sentence, trouble } from '../words.ts'

  const desk = useDesk()
  let found = $state<Service[]>()
  let picked = $state<number>()
  let typed = $state('')
  let protocol = $state<Protocol>('tcp')
  let to = $state<string[]>([])
  let wrong = $state('')
  let blocked = $state('')
  let field = $state<HTMLInputElement>()

  async function find() {
    found = undefined
    found = (await desk.run(services)) ?? []
  }
  onMount(find)

  let saved = $state<SavedPort[]>([])
  const load = async () => (saved = (await desk.run(settings))?.saved_ports ?? [])
  onMount(load)
  async function forget(it: SavedPort) {
    await desk.run(() => forgetPort(it.id))
    await load()
    desk.say(`${visible(it.name)} is not saved any more`)
  }

  const device = $derived(desk.device(to[0] ?? ''))
  const near = $derived(desk.punch.devices.filter((it) => desk.reachable?.includes(it.id)))
  // Ports come and go there, so also after everything that ended.
  const look = () => near.forEach((it) => void desk.look(it.id))
  const who = $derived(near.map((it) => it.id).join())
  $effect(() => {
    void [desk.over, who]
    untrack(look)
  })

  async function share() {
    ;[wrong, blocked] = ['', '']
    const service = typed.trim() ? undefined : found?.find((it) => it.port === picked)
    const port = service?.port ?? Number(typed.trim() || NaN)
    if (!Number.isInteger(port) || port < 1 || port > 65535) {
      wrong = found?.length ? 'Choose a program, or type a port from 1 to 65535.' : 'Type a port from 1 to 65535.'
      field?.focus()
      return
    }
    desk.failure = ''
    try {
      const id = await sharePort({
        port,
        protocol: service?.protocol ?? protocol,
        name: service ? service.name || service.program : '',
        to: device ? { with: 'device', id: device.id } : { with: 'code' },
      })
      desk.go('session', id)
    } catch (error) {
      const it = problem(error)
      if (it.code === 'needs_permission' && device) blocked = device.id
      else desk.fail(it)
    }
  }

  async function allow() {
    const changed = await desk.run(() => askPermissions(blocked, ['ports']))
    await desk.run(() => desk.punch.loadDevices())
    if (changed && device?.permissions.includes('ports')) await share()
  }
</script>

<svelte:window onfocus={look} />
<Back to="home" label="Home" title="Share a port" />
<div class="spread">
<div class="stack">
<div class="stack tight">
  {#if !found}
    <p role="status">Looking for running programs</p>
  {:else}
    <div class="buttons">
      <p class="label" id="services">{found.length ? 'Running on this computer' : 'No running program found'}</p>
      <button class="link note" onclick={find}>Look again</button>
    </div>
    {#if found.length}
      <div class="rows services" role="radiogroup" aria-labelledby="services">
        {#each found as it (it.port)}
          <label class="row">
            <input type="radio" name="service" value={it.port} bind:group={picked} onchange={() => (typed = '')} />
            <span class="grow"><span>{visible(it.name || it.program)}</span>{#if it.name}<span class="note name">{visible(it.program)}</span>{/if}</span>
            <b class="machine">{it.port}</b>
          </label>
        {/each}
      </div>
    {:else}
      <p class="note">Start the program first, or type its port.</p>
    {/if}
  {/if}
  <div class="buttons">
    <label for="port">Another port</label>
    <input
      class="input port" id="port" bind:this={field} bind:value={typed} oninput={() => (picked = undefined)}
      inputmode="numeric" maxlength="5" autocomplete="off" placeholder="3000" aria-invalid={!!wrong}
      aria-describedby={wrong ? 'port-wrong' : undefined} />
    {#if typed.trim()}
      <label for="protocol">Protocol</label>
      <select id="protocol" bind:value={protocol}>
        {#each Object.entries(protocols) as [value, text] (value)}<option {value}>{text}</option>{/each}
      </select>
    {/if}
  </div>
  {#if wrong}<p id="port-wrong" role="alert">{wrong}</p>{/if}
</div>
<Recipients label="Who can use it?" bind:to />
{#if blocked && device}
  <div class="box stack tight" role="alert">
    <p><Name text={device.name} /> may not use ports of this computer yet.</p>
    <div><button onclick={allow}>Change what it may do</button></div>
  </div>
{/if}
<div><button class="main large" onclick={share}>Share this port</button></div>
</div>

<section class="stack others">
  <h2 class="title">Ports of other devices</h2>
  <HaveCode button="Open the port" />
  {#if saved.length}
    <ul class="rows">
      {#each saved as it (it.id)}
        {const of = $derived(desk.device(it.device))}
        <li class="row">
          <div class="grow">
            <span class="name">{visible(it.name)}</span>
            <span class="note name">{of ? visible(of.name) : 'Not paired any more'}</span>
          </div>
          {#if of}<button class="main" aria-label="Open {visible(it.name)}" onclick={() => desk.begin(() => openSaved(it.id))}>Open</button>{/if}
          <button class="quiet" aria-label="Forget {visible(it.name)}" onclick={() => forget(it)}><Icon name="close" /></button>
        </li>
      {/each}
    </ul>
  {/if}
  {#if !desk.punch.devices.length}
    <p class="lead">Pair a device to use what it shares.</p>
  {:else if !near.length}
    <p class="lead">None of your devices can be reached now.</p>
  {/if}
  {#each near as it (it.id)}
    {const view = $derived(desk.views[it.id])}
    <!-- Only what can be used, or what is wrong. -->
    {#if view && (!('ports' in view) || view.ports.length)}
      <div class="one">
        <DeviceShape device={it} size={4.5} />
        <div class="stack tight">
          <h3><Name text={it.name} /></h3>
          {#if 'ports' in view}
            <ul class="rows">
              {#each view.ports as port (`${port.port} ${port.protocol}`)}
                <li class="row">
                  <span class="grow name">{portName(port)}</span>
                  <button aria-label="Open port {portName(port)}" onclick={() => desk.begin(() => usePort(it.id, port))}>Open</button>
                </li>
              {/each}
            </ul>
          {:else}<p class="note">{view.code === 'other' ? sentence(view.message) : `${trouble(view)}.`}</p>{/if}
        </div>
      </div>
    {/if}
  {/each}
  {#if near.length && near.every((it) => { const view = desk.views[it.id]; return view && 'ports' in view && !view.ports.length })}
    <p class="lead">They share nothing with this computer now.</p>
  {/if}
</section>
</div>

<style>
  .port { width: 6rem; }
  .services { max-height: 16rem; overflow: auto; }
  .services .row { width: 100%; margin-inline: 0; }
  .others { padding-top: 0.75rem; gap: 2rem; }
  .one { display: grid; grid-template-columns: auto minmax(0, 1fr); gap: 1.25rem; align-items: center; }
  @container app (max-width: 34rem) { .one { grid-template-columns: minmax(0, 1fr); } }
  h3 { font-size: 1.0625rem; color: var(--text); }
  .spread { grid-template-columns: minmax(0, 1.35fr) minmax(0, 1fr); }
  @container app (max-width: 52rem) { .spread { grid-template-columns: minmax(0, 1fr); } }
</style>
