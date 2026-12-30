<script lang="ts">
  import * as api from '../shared/api.ts'
  import { visible } from '../shared/format.ts'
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
      <p class="t2">{say.ports.text}</p>
      <div>
        {#each offers as { device, port } (`${device.id} ${port.port}`)}
          <Row
            icon="port" title={port.name ? `${port.port}, ${visible(port.name)}` : say.ports.port(port.port)} note={visible(device.name)}
            onclick={() => start(() => api.usePort(device.id, $state.snapshot(port)), 'list')} />
        {/each}
      </div>
      {#if !offers.length}<p role="status">{looking ? say.ports.looking : say.ports.empty}</p>{/if}
    </div>
  </div>
  {#snippet foot()}<button class="btn" onclick={() => nav.go({ at: 'share-port' })}>{say.ports.share}</button>{/snippet}
</Step>
