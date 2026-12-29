<script lang="ts">
  import {
    askPermissions, askRemove, askUnattended, chat, deny, denyUnattended, openTerminal,
  } from '../../shared/api.ts'
  import type { Device, Permission } from '../../shared/types.ts'
  import Back from '../Back.svelte'
  import { useDesk } from '../desk.svelte.ts'
  import Name from '../Name.svelte'
  import Switch from '../Switch.svelte'
  import { date, isPhone, moment, system, trouble } from '../words.ts'

  let { device }: { device: Device } = $props()
  const desk = useDesk()
  const name = $derived(device.name)
  const view = $derived(desk.views[device.id])
  const reach = $derived(
    desk.reachable ? (desk.reachable.includes(device.id) ? 'Reachable now.' : 'Not reachable now.') : '',
  )
  let hours = $state(1)

  $effect(() => {
    if (desk.reachable?.includes(device.id)) void desk.look(device.id)
  })

  const permissions: [Permission, string, string][] = [
    ['files', 'Can send files to this computer', 'You accept each time.'],
    ['ports', 'Can open ports that you share with it', 'Only those that you choose, one by one.'],
    ['chat', 'Can start a chat with you', 'You accept each time.'],
    ['terminal', 'Can ask to open a terminal on this computer', 'You are asked every time.'],
  ]
  const there: Record<Permission, string> = {
    files: 'send it files', ports: 'use ports that it shares', chat: 'start a chat', terminal: 'ask for a terminal',
  }
  const times = $derived(
    ([[1, '1 hour'], [8, '8 hours'], [24, '24 hours'], [24 * 7, '7 days'], [24 * 30, '30 days']] as [number, string][])
      // The core allows this only if the device can prove that a person is there.
      .filter(([time]) => time <= 24 || device.has_unlock),
  )

  // Turning on is a question outside this page. Turning off never is.
  async function change(permission: Permission, on: boolean) {
    await desk.run<unknown>(() => (on ? askPermissions(device.id, [permission]) : deny(device.id, permission)))
    await desk.run(() => desk.punch.loadDevices())
  }

  async function remove() {
    if (!(await desk.run(() => askRemove(device.id)))) return
    await desk.run(() => desk.punch.loadDevices())
    desk.go('devices')
    desk.tell('The device was removed.')
  }

  function sentence(all: Permission[]) {
    if (!all.length) return 'Nothing yet. The person there decides that.'
    return `You can ${all.map((it) => there[it]).join(', ').replace(/, ([^,]*)$/, ' and $1')}.`
  }
</script>

<Back to="devices">All devices</Back>
<h1 id="title" tabindex="-1"><Name text={name} /></h1>
<p class="lead">{system(device.platform)}. Words compared on {date(device.paired_at)}. {reach}</p>
<div class="buttons">
  <button class="main" onclick={() => desk.pick(device.id)}>Send files</button>
  <button onclick={() => desk.begin(() => chat({ with: 'device', id: device.id }))}>Chat</button>
  {#if !isPhone(device.platform)}
    <button onclick={() => desk.run(() => openTerminal(device.id))}>Ask for a terminal</button>
  {/if}
</div>

<section class="stack tight">
  <h2>What <Name text={name} /> may do here</h2>
  <div class="rows">
    {#each permissions as [permission, text, note] (permission)}
      <Switch label={text} on={device.permissions.includes(permission)} change={(on) => change(permission, on)}>
        {#if permission === 'terminal'}<b class="warn">Full access to your account.</b>{/if} {note}
        {#if permission === 'terminal' && device.permissions.includes('terminal') && desk.here && !desk.here.hosting}
          Terminals of this computer are turned off in the settings, so it cannot ask now.{/if}
      </Switch>
    {/each}
  </div>
  {#if device.permissions.includes('terminal')}
    <div class="box stack tight">
      <h3>Without asking</h3>
      {#if device.unattended_until && new Date(device.unattended_until) > new Date()}
        <p><b class="warn">Nobody here is asked</b> until {moment(device.unattended_until).replace('Today ', '')}.</p>
        <div><button onclick={() => desk.run(async () => { await denyUnattended(device.id); await desk.punch.loadDevices() })}>Ask me again</button></div>
      {:else}
        <p class="note">For a computer that nobody sits at. It always ends by itself.</p>
        <div class="buttons">
          <label for="hours">Let it open terminals for</label>
          <select id="hours" bind:value={hours}>{#each times as [value, text] (value)}<option {value}>{text}</option>{/each}</select>
          <button class="warn" onclick={() => desk.run(async () => { await askUnattended(device.id, hours); await desk.punch.loadDevices() })}>Allow</button>
        </div>
      {/if}
    </div>
  {/if}
</section>

<section class="stack tight">
  <h2>What you may do there</h2>
  <p class="lead">
    {#if view && 'permissions' in view}{sentence(view.permissions)}
    {:else if view}{trouble(view)}.
    {:else if desk.reachable?.includes(device.id)}Asking the device
    {:else}Not known while it is not reachable.{/if}
  </p>
</section>
<div><button class="warn" onclick={remove}>Remove device</button></div>
