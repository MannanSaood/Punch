<script lang="ts">
  // What other devices offer to this phone, and one port of this phone for them.
  import * as api from '../shared/api.ts'
  import { visible } from '../shared/format.ts'
  import type { Protocol, SavedPort, Target } from '../shared/types.ts'
  import { active, punch, run, start, stopping, subject, who } from './app.svelte.ts'
  import HaveCode from './HaveCode.svelte'
  import { Looks } from './look.svelte.ts'
  import { nav } from './nav.svelte.ts'
  import Row from './Row.svelte'
  import Step from './Step.svelte'
  import { say } from './text.ts'

  const looks = new Looks()
  $effect(() => looks.watch(() => punch.devices.map((it) => it.id), true))

  const open = $derived(active().filter((it) => it.kind === 'use_port' || it.kind === 'share_port'))
  let kept = $state<SavedPort[]>([])
  $effect(() => void run(async () => (kept = (await api.settings()).saved_ports)))
  type Same = { port: number; protocol: Protocol }
  const isOpen = (device: string, port: Same) =>
    open.some((it) => it.kind === 'use_port' && it.peer?.id === device && it.port?.port === port.port && it.port.protocol === port.protocol)
  const saved = $derived(
    kept.flatMap((port) => {
      const device = punch.devices.find((it) => it.id === port.device)
      return device && !isOpen(device.id, port) ? [{ device, port }] : []
    }),
  )
  const offers = $derived(
    punch.devices.flatMap((device) =>
      (looks.of[device.id]?.ports ?? [])
        // One that is open or saved is in a list above.
        .filter((port) => !isOpen(device.id, port) && !saved.some((it) => it.device.id === device.id && it.port.port === port.port))
        .map((port) => ({ device, port })),
    ),
  )
  const looking = $derived(punch.devices.some((it) => looks.of[it.id] === undefined))

  let typed = $state('8080')
  let protocol = $state<Protocol>('tcp')
  const kinds = Object.entries(say.ports.kinds) as [Protocol, string][]
  const port = $derived(/^\d{1,5}$/.test(typed) ? Number(typed) : 0)
  const good = $derived(port >= 1 && port <= 65535)
  // Others may not use ports of this phone at all until that is turned on.
  const able = $derived(punch.devices.filter((it) => it.permissions.includes('ports')))
  const share = (to: Target) => start(() => api.sharePort({ port, protocol, to }))
</script>

<Step title={say.ports.title}>
  <div class="scroll">
    <div class="stack">
      <HaveCode what="ports" />
      {#if open.length}
        <section>
          <h2 class="lab">{say.home.running}</h2>
          {#each open as it (it.id)}
            <Row icon="port" title={subject(it)} note={stopping.has(it.id) ? say.stopping : who(it)} disabled={stopping.has(it.id)} onclick={() => nav.go({ at: 'session', id: it.id })} />
          {/each}
        </section>
      {/if}
      {#if saved.length}
        <section>
          <h2 class="lab">{say.ports.saved}</h2>
          {#each saved as { device, port } (port.id)}
            <Row icon="port" title={visible(port.name)} note={`${visible(device.name)}, ${say.ports.port(port.port, port.protocol)}`} onclick={() => start(() => api.openSaved(port.id), 'list')} />
          {/each}
        </section>
      {/if}
      {#if punch.devices.length && (offers.length || !saved.length)}
        <section>
          <h2 class="lab">{say.ports.offered}</h2>
          {#each offers as { device, port } (`${device.id} ${port.port} ${port.protocol}`)}
            <Row
              icon="port" title={visible(port.name) || say.ports.port(port.port, port.protocol)}
              note={port.name ? `${visible(device.name)}, ${say.ports.port(port.port, port.protocol)}` : visible(device.name)}
              onclick={() => start(() => api.usePort(device.id, $state.snapshot(port)), 'list')} />
          {:else}
            <p class="n t2 none" role="status">{looking ? say.devices.looking : say.ports.none}</p>
          {/each}
        </section>
      {/if}
      <section>
        <h2 class="lab" id="which">{say.ports.which}</h2>
        <div class="panel stack near">
          <input class="field" inputmode="numeric" maxlength="5" autocomplete="off" bind:value={typed} aria-label={say.ports.field} aria-invalid={!good} />
          {#if !good}<p role="alert">{say.ports.range}</p>{/if}
          <div class="one-of" role="radiogroup" aria-label={say.ports.kind}>
            {#each kinds as [kind, name] (kind)}
              <label><input type="radio" name="kind" aria-label={name} value={kind} bind:group={protocol} /><span>{name}</span></label>
            {/each}
          </div>
          {#if protocol !== 'tcp'}<p class="n t2">{say.ports.kindNote}</p>{/if}
          <p class="n t2">{say.ports.codeNote}</p>
        </div>
      </section>
      {#if good && able.length}
        <section>
          <h2 class="lab">{say.ports.for}</h2>
          {#each able as it (it.id)}
            <Row device={it} near={looks.near(it.id)} title={visible(it.name)} note={looks.reach(it.id)} onclick={() => share({ with: 'device', id: it.id })} />
          {/each}
        </section>
      {/if}
    </div>
  </div>
  {#snippet foot()}
    <button class="btn p" disabled={!good} onclick={() => share({ with: 'code' })}>{say.ports.share}</button>
  {/snippet}
</Step>

<style>
  .none { padding: 0 4px; }
  .one-of { display: flex; flex-wrap: wrap; gap: 3px; }
  label { flex: 1 1 72px; position: relative; display: grid; }
  input[type='radio'] { position: absolute; inset: 0; width: 100%; height: 100%; opacity: 0; }
  label span { min-height: 48px; padding: 8px 12px; display: grid; place-items: center; background: var(--raised); border-radius: 8px; font-weight: 600; transition: border-radius .5s var(--spring), background .15s, color .15s; }
  label:first-child span { border-top-left-radius: 24px; border-bottom-left-radius: 24px; }
  label:last-child span { border-top-right-radius: 24px; border-bottom-right-radius: 24px; }
  :checked + span { background: var(--text); color: var(--bg); border-radius: 24px; }
  :focus-visible + span { outline: 2px solid var(--text); outline-offset: 2px; }
</style>
