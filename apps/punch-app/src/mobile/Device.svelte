<script lang="ts">
  import * as api from '../shared/api.ts'
  import { visible } from '../shared/format.ts'
  import type { Permission } from '../shared/types.ts'
  import { active, deviceName, punch, run, start, subject } from './app.svelte.ts'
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

  const near = $derived(looks.online?.includes(id) ?? false)
  // A phone never lets anybody open a terminal on it, so that is not a choice.
  const mine: [Permission, IconName][] = [['files', 'file'], ['ports', 'port'], ['chat', 'chat']]

  // What runs with it now, and what it offers besides.
  const open = $derived(active().filter((it) => it.peer?.id === id && (it.kind === 'use_port' || it.kind === 'share_port')))
  const offers = $derived((view?.ports ?? []).filter((port) => !open.some((it) => it.kind === 'use_port' && it.port?.port === port.port)))
  const computer = $derived(device && device.platform !== 'android' && device.platform !== 'ios')
  const allowed = $derived(view?.permissions.includes('terminal') ?? false)

  // Turning something on opens a question. Turning it off works at once.
  let busy = $state(false)
  const change = (permission: Permission, on: boolean) =>
    run(async () => {
      busy = true
      try {
        await (on ? api.askPermissions(id, [permission]) : api.deny(id, permission))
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

<Step title={say.device.title}>
  <div class="scroll">
    {#if device}
      <div class="stack">
        <div class="who touch">
          <Shape is={formOf(name)} size={6} look={near ? 'full' : 'line'} alive={near}><Icon name={computer ? 'devices' : 'phone'} size={40} weight={1.4} /></Shape>
          <p class="name large">{name}</p>
          <p class="n t2" role="status">{!looks.online ? say.devices.looking : near ? say.devices.reachable : say.devices.away}</p>
        </div>
        <div class="does">
          <button onclick={() => nav.go({ at: 'send', to: id })}><Icon name="up" />{say.device.send}</button>
          <button onclick={() => start(() => api.chat({ with: 'device', id }), 'list')}><Icon name="chat" />{say.device.chat}</button>
          {#if computer}
            <button disabled={!allowed} aria-describedby={allowed ? undefined : 'no-terminal'} onclick={() => run(() => api.openTerminal(id))}><Icon name={allowed ? 'terminal' : 'lock'} />{say.device.terminal}</button>
          {/if}
        </div>
        {#if computer && view && !allowed}<p class="n t2 mid-text" id="no-terminal">{say.device.noTerminal(name)}</p>{/if}
        {#if open.length || offers.length}
          <section>
            <h2 class="lab">{say.device.ports}</h2>
            {#each open as it (it.id)}
              <Row icon="port" title={subject(it)} note={say.device.portOpen} onclick={() => nav.go({ at: 'session', id: it.id })} />
            {/each}
            {#each offers as port (`${port.port} ${port.protocol}`)}
              <Row
                icon="port" title={visible(port.name) || say.ports.port(port.port)} note={port.name ? say.ports.port(port.port) : say.device.portOffered}
                onclick={() => start(() => api.usePort(id, $state.snapshot(port)), 'list')} />
            {/each}
          </section>
        {/if}
        <section>
          <h2 class="lab">{say.device.here}</h2>
          {#each mine as [permission, icon] (permission)}
            {const on = $derived(device.permissions.includes(permission))}
            <Switch {icon} title={say.device.may[permission]} label={say.device.mayLabel[permission]} note={on ? say.device.how[permission] : say.off} {on} {busy} change={(on) => change(permission, on)} />
          {/each}
        </section>
        <More title={say.device.more}>
          <p>{say.device.compared(date.format(new Date(device.paired_at)))}</p>
          <p>{view ? say.device.there(view.permissions.map((it) => say.device.may[it])) : view === null ? say.device.thereAway : say.devices.looking}</p>
        </More>
        <button class="btn warn quiet" onclick={remove}>{say.device.remove}</button>
      </div>
    {/if}
  </div>
</Step>

<style>
  .who { display: grid; justify-items: center; gap: 4px; text-align: center; }
  .who :global(.shape) { margin-bottom: 10px; }
  .does { display: flex; flex-wrap: wrap; gap: 8px; }
  .does button { flex: 1 1 88px; min-height: 84px; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 8px; border-radius: 26px; background: var(--card); font-weight: 600; font-size: .9375rem; transition: flex-grow .5s var(--spring), border-radius .5s var(--spring), background .15s; }
  .does button:active { flex-grow: 1.35; border-radius: 16px; background: var(--raised); }
  .does button:disabled { color: var(--text-3); }
</style>
