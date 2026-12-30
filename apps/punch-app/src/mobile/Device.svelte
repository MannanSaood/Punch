<script lang="ts">
  import * as api from '../shared/api.ts'
  import { visible } from '../shared/format.ts'
  import type { Permission } from '../shared/types.ts'
  import { deviceName, punch, run, start } from './app.svelte.ts'
  import { Looks } from './look.svelte.ts'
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

  // A phone never lets anybody open a terminal on it, so that is not a choice.
  const mine: [Permission, string][] = [
    ['files', say.device.mayFiles],
    ['ports', say.device.mayPorts],
    ['chat', say.device.mayChat],
  ]
  const theirs = $derived.by(() => {
    const texts: Record<Permission, string> = {
      files: say.device.thereFiles(name),
      ports: say.device.therePorts,
      chat: say.device.thereChat,
      terminal: say.device.thereTerminal(name),
    }
    return view?.permissions.map((it) => texts[it]) ?? []
  })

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
        <div>
          <p class="name large">{name}</p>
          <p class="t2">
            <span role="status">{!looks.online ? say.devices.looking : looks.online.includes(id) ? say.devices.reachable : say.devices.away}.</span>
            {say.device.compared(date.format(new Date(device.paired_at)))}
          </p>
        </div>
        <div>
          <Row icon="up" title={say.device.send} note={say.device.sendNote(name)} onclick={() => nav.go({ at: 'send', to: id })} />
          {#if view?.permissions.includes('terminal')}
            <Row icon="terminal" title={say.device.terminal} note={say.device.terminalNote(name)} onclick={() => run(() => api.openTerminal(id))} />
          {/if}
          <Row icon="chat" title={say.device.chat} note={say.device.chatNote} onclick={() => start(() => api.chat({ with: 'device', id }), 'list')} />
        </div>
        <section>
          <h2 class="lab">{say.device.here(name)}</h2>
          {#each mine as [permission, text] (permission)}
            <Switch title={text} on={device.permissions.includes(permission)} {busy} change={(on) => change(permission, on)} />
          {/each}
        </section>
        <section class="stack">
          <h2 class="lab">{say.device.there(name)}</h2>
          {#if view}
            {#each theirs as text}<p class="note">{text}</p>{:else}<p class="note">{say.device.thereNothing}</p>{/each}
          {:else}
            <p class="note">{view === null ? say.device.thereAway(name) : say.devices.looking}</p>
          {/if}
          <p class="n t2">{say.device.thereNote(name)}</p>
        </section>
        <button class="btn warn" onclick={remove}>{say.device.remove}</button>
      </div>
    {/if}
  </div>
</Step>
