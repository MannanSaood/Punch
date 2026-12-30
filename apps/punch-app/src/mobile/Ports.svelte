<script lang="ts">
  // What other devices offer to this phone, and one port of this phone for them.
  import * as api from '../shared/api.ts'
  import { visible } from '../shared/format.ts'
  import type { Target } from '../shared/types.ts'
  import { active, punch, start, subject, who } from './app.svelte.ts'
  import { Looks } from './look.svelte.ts'
  import { nav } from './nav.svelte.ts'
  import Row from './Row.svelte'
  import Step from './Step.svelte'
  import { say } from './text.ts'

  const looks = new Looks()
  $effect(() => looks.watch(() => punch.devices.map((it) => it.id), true))

  const open = $derived(active().filter((it) => it.kind === 'use_port' || it.kind === 'share_port'))
  const offers = $derived(
    punch.devices.flatMap((device) =>
      (looks.of[device.id]?.ports ?? [])
        // One that is open already is in the list above.
        .filter((port) => !open.some((it) => it.kind === 'use_port' && it.peer?.id === device.id && it.port?.port === port.port))
        .map((port) => ({ device, port })),
    ),
  )
  const looking = $derived(punch.devices.some((it) => looks.of[it.id] === undefined))

  let typed = $state('8080')
  const port = $derived(/^\d{1,5}$/.test(typed) ? Number(typed) : 0)
  const good = $derived(port >= 1 && port <= 65535)
  // Others may not use ports of this phone at all until that is turned on.
  const able = $derived(punch.devices.filter((it) => it.permissions.includes('ports')))
  const share = (to: Target) => start(() => api.sharePort({ port, protocol: 'tcp', to }))
</script>

<Step title={say.ports.title}>
  <div class="scroll">
    <div class="stack">
      {#if open.length}
        <section>
          <h2 class="lab">{say.home.running}</h2>
          {#each open as it (it.id)}
            <Row icon="port" title={subject(it)} note={who(it)} onclick={() => nav.go({ at: 'session', id: it.id })} />
          {/each}
        </section>
      {/if}
      {#if punch.devices.length}
        <section>
          <h2 class="lab">{say.ports.offered}</h2>
          {#each offers as { device, port } (`${device.id} ${port.port} ${port.protocol}`)}
            <Row
              icon="port" title={visible(port.name) || say.ports.port(port.port)}
              note={port.name ? `${visible(device.name)}, ${port.port}` : visible(device.name)}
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
</style>
