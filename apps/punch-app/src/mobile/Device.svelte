<script lang="ts">
  import * as api from '../shared/api.ts'
  import { visible } from '../shared/format.ts'
  import type { Permission } from '../shared/types.ts'
  import { active, deviceName, here, punch, run, start, stopping, subject } from './app.svelte.ts'
  import { formOf } from '../shared/alive/body.ts'
  import Shape from '../shared/alive/Shape.svelte'
  import Icon, { type IconName } from './Icon.svelte'
  import { Looks } from './look.svelte.ts'
  import More from './More.svelte'
  import { nav } from './nav.svelte.ts'
  import Row from './Row.svelte'
  import Step from './Step.svelte'
  import Switch from './Switch.svelte'
  import { say } from './text.ts'

  let { id }: { id: string } = $props()
  const device = $derived(punch.devices.find((it) => it.id === id))
  const name = $derived(deviceName(id))
  const looks = new Looks()
  $effect(() => looks.watch(() => [id], true))
  const view = $derived(looks.of[id])
  const date = new Intl.DateTimeFormat(undefined, { day: 'numeric', month: 'long', year: 'numeric' })

  const near = $derived(looks.near(id))
  const computer = $derived(device && device.platform !== 'android' && device.platform !== 'ios')
  // A phone never lets anybody open a terminal on it, so that is not a choice.
  const mine = $derived<[Permission, IconName][]>([['files', 'file'], ['clipboard', 'clipboard'], ['ports', 'port'], ['chat', 'chat'], ['find', 'ring'], ['tv', 'cast'], ...(computer ? ([['phone', 'phone']] as [Permission, IconName][]) : [])])

  // What runs with it now, and what it offers besides.
  const open = $derived(active().filter((it) => it.peer?.id === id && (it.kind === 'use_port' || it.kind === 'share_port')))
  const offers = $derived((view?.ports ?? []).filter((port) => !open.some((it) => it.kind === 'use_port' && it.port?.port === port.port && it.port.protocol === port.protocol)))
  const rings = $derived(near && !computer && (view?.permissions.includes('find') ?? false))
  let ringing = $state(false)
  const ring = () =>
    run(async () => {
      ringing = true
      try {
        await api.ring(id)
        rung = true
        setTimeout(() => (rung = false), 30_000)
      } finally {
        ringing = false
      }
    })
  let rung = $state(false)
  const allowed = $derived(view?.permissions.includes('terminal') ?? false)
  const controls = $derived(view?.permissions.some((it) => it === 'control' || it === 'media') ?? false)

  // Turning something on opens a question. Turning it off works at once.
  let busy = $state(false)
  const change = (permission: Permission, on: boolean) => set(() => (on ? api.askPermissions(id, [permission]) : api.deny(id, permission)))
  const unasked = (on: boolean) => set(() => (on ? api.askUnaskedFiles(id) : api.denyUnaskedFiles(id)))
  const shared = (on: boolean) => set(() => (on ? api.askSharedClipboard(id) : api.denySharedClipboard(id)))
  // Android has a switch of its own, which only a person can turn on.
  let readable = $state(true)
  const lookAgain = async () => {
    if (!document.hidden && device?.notified) readable = await api.mayReadNotifications()
  }
  $effect(() => void run(lookAgain))
  const notices = (on: boolean) =>
    set(async () => {
      if (!on) return api.denyNotifications(id)
      if ((await api.askNotifications(id)) && !(await api.mayReadNotifications())) await api.openNotifications()
    })
  const set = (work: () => Promise<unknown>) =>
    run(async () => {
      busy = true
      try {
        await work()
        await punch.loadDevices()
      } finally {
        busy = false
      }
    })
  const remove = () =>
    run(async () => {
      if (await api.askRemove(id)) nav.back()
    })
</script>

<svelte:document onvisibilitychange={() => void run(lookAgain)} />

<Step title={say.device.title}>
  <div class="scroll">
    {#if device}
      <div class="stack">
        <div class="who touch">
          <Shape is={formOf(name)} size={6} look={near ? 'full' : 'line'} alive={near}><Icon name={computer ? 'devices' : 'phone'} size={40} weight={1.4} /></Shape>
          <button class="named" aria-label={say.device.rename(name)} onclick={() => nav.go({ at: 'edit', what: 'device', id })}>
            <span class="name large">{name}</span><Icon name="edit" size={18} weight={1.8} />
          </button>
          <p class="n t2" role="status">{looks.reach(id)}{near && view?.battery ? `, ${say.device.battery(view.battery)}` : ''}</p>
        </div>
        <div class={['does', { four: rings, five: computer }]}>
          <button onclick={() => nav.go({ at: 'send', to: id })}><Icon name="up" />{say.device.send}</button>
          <button onclick={() => start(() => api.chat({ with: 'device', id }), 'list')}><Icon name="chat" />{say.device.chat}</button>
          <button aria-label={say.device.clipboardLabel} onclick={() => start(() => api.sendClipboard(id), 'list')}><Icon name="clipboard" />{say.clipboard}</button>
          {#if computer}
            <button disabled={!allowed} aria-describedby={allowed ? undefined : 'locked'} onclick={() => run(() => api.openTerminal(id))}><Icon name={allowed ? 'terminal' : 'lock'} />{say.device.terminal}</button>
            <button disabled={!controls} aria-describedby={controls ? undefined : 'locked'} onclick={() => nav.go({ at: 'remote', id })}><Icon name={controls ? 'remote' : 'lock'} />{say.device.remote}</button>
          {:else if rings}
            <button disabled={ringing} onclick={ring}><Icon name="ring" />{rung ? say.device.rings : say.device.ring}</button>
          {/if}
        </div>
        {#if computer && view && !(allowed && controls)}<p class="n t2 mid-text" id="locked">{say.device.locked(name, !allowed && say.device.shell, !controls && say.device.control)}</p>{/if}
        {#if open.length || offers.length}
          <section>
            <h2 class="lab">{say.device.ports}</h2>
            {#each open as it (it.id)}
              <Row icon="port" title={subject(it)} note={stopping.has(it.id) ? say.stopping : say.device.portOpen} disabled={stopping.has(it.id)} onclick={() => nav.go({ at: 'session', id: it.id })} />
            {/each}
            {#each offers as port (`${port.port} ${port.protocol}`)}
              <Row
                icon="port" title={visible(port.name) || say.ports.port(port.port, port.protocol)} note={port.name ? say.ports.port(port.port, port.protocol) : say.device.portOffered}
                onclick={() => start(() => api.usePort(id, $state.snapshot(port)), 'list')} />
            {/each}
          </section>
        {/if}
        <section>
          <h2 class="lab">{say.device.here}</h2>
          {#each mine as [permission, icon] (permission)}
            {const on = $derived(device.permissions.includes(permission))}
            <Switch {icon} title={say.device.may[permission]} label={permission === 'phone' && here.basic ? say.device.maySee : say.device.mayLabel[permission]} note={!on ? say.off : permission === 'files' && device.unasked_files ? say.device.howUnasked : permission === 'clipboard' && device.unasked_text ? say.device.howShared : say.device.how[permission]} {on} {busy} change={(on) => change(permission, on)} />
            {#if permission === 'files' && on}
              <Switch icon="image" title={say.device.unasked} note={device.unasked_files ? say.device.unaskedNote : say.off} on={device.unasked_files} {busy} change={unasked} />
            {:else if permission === 'clipboard'}
              <Switch icon="devices" title={say.device.shared} note={device.unasked_text ? say.device.sharedNote(device.platform === 'linux') : say.off} on={device.unasked_text} {busy} change={shared} />
            {/if}
          {/each}
          {#if computer && !here.basic}
            <Switch icon="notice" title={say.device.notices} note={device.notified ? say.device.noticesNote : say.off} on={device.notified} {busy} change={notices} />
            {#if device.notified && !readable}<Row icon="warn" title={say.device.noticesOff} note={say.device.noticesOffNote} onclick={() => run(api.openNotifications)} />{/if}
          {/if}
        </section>
        <More title={say.device.more}>
          {#if device.called_itself}<p>{say.device.calledItself(visible(device.called_itself))}</p>{/if}
          <p>{say.device.compared(date.format(new Date(device.paired_at)))}</p>
          <p>{view ? say.device.there(view.permissions.map((it) => say.device.may[it])) : view === null ? say.device.thereAway : say.devices.looking}</p>
        </More>
        <button class="btn warn quiet" onclick={remove}>{say.device.remove}</button>
      </div>
    {/if}
  </div>
</Step>

<style>
  .four button { flex-basis: 40%; }
  .five button { flex-basis: 30%; }
  .who { display: grid; justify-items: center; gap: 4px; text-align: center; }
  .named { display: inline-flex; align-items: center; gap: 8px; max-width: 100%; min-height: 48px; padding: 0 12px; border-radius: 24px; transition: border-radius .5s var(--spring), background .15s; }
  .named .name { min-width: 0; }
  .named :global(svg) { flex: none; color: var(--text-2); }
  .named:active { background: var(--raised-2); border-radius: 14px; }
  .who :global(.shape) { margin-bottom: 10px; }
</style>
