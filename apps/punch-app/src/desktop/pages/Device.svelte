<script lang="ts">
  import { tick } from 'svelte'
  import {
    askPermissions, askRemove, askSharedClipboard, askUnaskedFiles, askUnattended, chat, deny, denySharedClipboard, denyUnaskedFiles, denyUnattended, openPhone, openTerminal, ring, sendClipboard, setClipboardKey,
  } from '../../shared/api.ts'
  import type { Device, Permission } from '../../shared/types.ts'
  import Back from '../Back.svelte'
  import { PASTE, useDesk } from '../desk.svelte.ts'
  import DeviceShape from '../DeviceShape.svelte'
  import Icon from '../Icon.svelte'
  import More from '../More.svelte'
  import Name from '../Name.svelte'
  import { canSee } from '../phone/can.ts'
  import NameField from '../NameField.svelte'
  import Switch from '../Switch.svelte'
  import { date, isPhone, moment, system, trouble } from '../words.ts'

  let { device }: { device: Device } = $props()
  const desk = useDesk()
  const name = $derived(device.name)
  const view = $derived(desk.views[device.id])
  const reach = $derived(
    desk.reachable && !desk.reachable.includes(device.id) ? 'Not reachable now'
      : view && 'battery' in view && view.battery ? `Battery ${view.battery.percent} %${view.battery.charging ? ', charging' : ''}` : '',
  )
  let hours = $state(1)
  let naming = $state(false)
  async function named() {
    naming = false
    await tick()
    document.getElementById('rename')?.focus()
  }

  // The device is a new object after every change to any of them.
  const id = $derived(device.id)
  const near = $derived(!!desk.reachable?.includes(id))
  $effect(() => {
    if (near) void desk.look(id)
  })

  const rings = $derived(near && isPhone(device.platform) && !!view && 'permissions' in view && view.permissions.includes('find'))
  const sees = $derived(canSee() && near && device.platform === 'android' && !!view && 'permissions' in view && view.permissions.includes('phone'))
  async function makeRing() {
    await desk.run(async () => {
      await ring(device.id)
      desk.tell('It rings for half a minute.')
    })
  }

  const alone = $derived(!!device.unattended_until && new Date(device.unattended_until) > new Date())
  const permissions: [Permission, string, string][] = $derived([
    ['files', 'Send files to this computer', device.unasked_files ? 'Asks you, except for pictures and the like' : 'Asks you every time'],
    ['clipboard', 'Send you text to paste', device.unasked_text ? 'Does not ask. You share the clipboard' : 'Asks you every time. It never reads your clipboard'],
    ['ports', 'Open ports that you share', 'Only those that you choose'],
    ['chat', 'Start a chat', 'Asks you every time'],
    ...(isPhone(device.platform) ? ([['notifications', 'Show its notifications here', 'Turn it on there too']] as [Permission, string, string][]) : []),
    ['tv', 'Show its screen on a TV near here', 'Does not ask'],
    ...(desk.here?.can_control ? ([['media', 'Play, pause and change the volume', 'Does not ask']] as [Permission, string, string][]) : []),
    ['terminal', 'Open a terminal here', alone ? 'Does not ask now' : 'Asks you every time'],
    ...(desk.here?.can_control ? ([['control', 'Use the pointer and the keyboard', 'Asks you every time']] as [Permission, string, string][]) : []),
  ])
  const there: Record<Permission, string> = {
    files: 'send it files', clipboard: 'send it text to paste', ports: 'use ports that it shares', chat: 'start a chat', find: 'make it ring', notifications: 'show your notifications there', tv: 'show your screen on a TV there', phone: 'see its screen', media: 'play and pause there', terminal: 'open a terminal', control: 'use its pointer',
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

  $effect(() => void desk.loadDesktop())
  const pastes = $derived(desk.desktop?.clipboard_to === device.id)
  async function shortcut(on: boolean) {
    await desk.run(() => setClipboardKey(on ? device.id : null))
    await desk.loadDesktop()
  }

  async function unasked(on: boolean) {
    await desk.run<unknown>(() => (on ? askUnaskedFiles(device.id) : denyUnaskedFiles(device.id)))
    await desk.run(() => desk.punch.loadDevices())
  }

  async function sharesClipboard(on: boolean) {
    await desk.run<unknown>(() => (on ? askSharedClipboard(device.id) : denySharedClipboard(device.id)))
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

<Back to="devices" label="Devices" />
<div class="spread fill">
<div class="who touch">
  <DeviceShape {device} size={19} />
  {#if naming}<NameField {id} {name} done={named} />
  {:else}
    <div class="named">
      <h1 id="title" tabindex="-1"><Name text={name} /></h1>
      <button class="square" id="rename" aria-label="Change the name" title="Change the name" onclick={() => (naming = true)}><Icon name="edit" /></button>
    </div>
  <p class="lead">{reach}</p>
<div class="buttons">
  <button class="main large" onclick={() => desk.pick(device.id)}>Send files</button>
  <button class="large" onclick={() => desk.begin(() => chat({ with: 'device', id: device.id }))}>Chat</button>
  <button class="large" onclick={() => desk.begin(() => sendClipboard(device.id))}>Send clipboard</button>
  {#if !isPhone(device.platform)}
    <button class="large" onclick={() => desk.run(() => openTerminal(device.id))}>Terminal</button>
  {:else}
    {#if sees}<button class="large" onclick={() => desk.run(() => openPhone(device.id))}>Show screen</button>{/if}
    {#if rings}<button class="large" onclick={makeRing}>Ring</button>{/if}
  {/if}
</div>
  {/if}
</div>
<div class="stack">

{#if desk.desktop}
  <div class="rows"><Switch label="Share the clipboard" on={device.unasked_text} change={sharesClipboard}>
    {#if !desk.desktop.shares_copied}What is copied there can be pasted here. Linux does not tell Punch what is a password, so nothing that you copy here goes there by itself.
    {:else if device.platform === 'linux'}What you copy here can be pasted there. Linux does not tell Punch what is a password, so nothing that is copied there comes here by itself.
    {:else if isPhone(device.platform)}What you copy here can be pasted there. What is copied there comes here when Punch is opened there.
    {:else}Copy on one, paste on the other. Text only, and not what a password manager marks as secret.{/if}
    Turn it on there too.
  </Switch></div>
{/if}

<section class="stack tight">
  <h2>What <Name text={name} /> may do here</h2>
  <div class="rows">
    {#each permissions as [permission, text, note] (permission)}
      <Switch label={text} on={device.permissions.includes(permission)} change={(on) => change(permission, on)}>
        {#if permission === 'terminal' || permission === 'control'}<b class="warn">Full access to your account.</b>{/if}
        {device.permissions.includes(permission) ? note : ''}
        {#if permission === 'terminal' && device.permissions.includes('terminal') && desk.here && !desk.here.hosting}
          Terminals of this computer are turned off in the settings, so it cannot do this now.{/if}
      </Switch>
    {/each}
  </div>
  {#if device.permissions.includes('terminal')}
    <div class="box stack tight">
      <h3>Without asking</h3>
      {#if alone}
        <p><b class="warn">Nobody here is asked</b> until {moment(device.unattended_until!).replace('Today ', '')}.</p>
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

<More title="More about this device">
  <p>{system(device.platform)}. {#if device.called_itself}It called itself <Name text={device.called_itself} /> when you paired it. {/if}You compared the words on {date(device.paired_at)}.</p>
  <p>
    {#if view && 'permissions' in view}{sentence(view.permissions)}
    {:else if view}{trouble(view)}.
    {:else if desk.reachable?.includes(device.id)}Asking the device
    {:else}What you may do there is not known while it is not reachable.{/if}
  </p>
  {#if device.permissions.includes('files')}
    <div class="rows"><Switch label="Save its pictures and the like without asking" on={device.unasked_files} change={unasked}>
      Pictures, sound, video and plain text, up to 1 GB a day. Everything else still asks.
    </Switch></div>
  {/if}
  {#if desk.desktop}
    <div class="rows"><Switch label="Send my clipboard here with {PASTE}" on={pastes} change={shortcut}>
      {#if pastes && desk.desktop.clipboard_shortcut === 'taken'}<b class="warn">This does not work now.</b> Another program uses {PASTE}.
      {:else if pastes && desk.desktop.clipboard_shortcut === 'unsupported'}<b class="warn">This does not work.</b> This desktop does not let Punch have a shortcut.
      {:else}Works from any program, for one device. Only when you press it.{/if}
    </Switch></div>
  {/if}
  <div><button class="warn" onclick={remove}>Remove device</button></div>
</More>
</div>
</div>

<style>
  .who { display: grid; grid-template-columns: minmax(0, 1fr); justify-items: center; gap: 0.75rem; text-align: center; min-width: 0; }
  .who > * { max-width: 100%; }
  .who > :global(.shape) { max-width: none; margin-bottom: 0.75rem; }
  .named { display: flex; align-items: center; justify-content: center; gap: 0.5rem; }
  .named h1 { min-width: 0; }
  .who .buttons { justify-content: center; margin-top: 0.75rem; }
</style>
