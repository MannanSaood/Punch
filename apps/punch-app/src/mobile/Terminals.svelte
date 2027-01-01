<script lang="ts">
  import * as api from '../shared/api.ts'
  import Shape from '../shared/alive/Shape.svelte'
  import { visible } from '../shared/format.ts'
  import { punch, run } from './app.svelte.ts'
  import Icon from './Icon.svelte'
  import { Looks } from './look.svelte.ts'
  import { nav } from './nav.svelte.ts'
  import Row from './Row.svelte'
  import Step from './Step.svelte'
  import { say } from './text.ts'

  // Phones never host a terminal.
  const computers = $derived(punch.devices.filter((it) => it.platform !== 'android' && it.platform !== 'ios'))
  const looks = new Looks()
  $effect(() => looks.watch(() => computers.map((it) => it.id), true))

  const allowed = (id: string) => looks.of[id]?.permissions.includes('terminal') ?? false
  function note(id: string, name: string) {
    const view = looks.of[id]
    if (view === undefined) return say.devices.looking
    if (view === null) return say.devices.away
    return allowed(id) ? say.devices.reachable : say.device.locked(name, say.device.shell)
  }
</script>

<Step title={say.terminal}>
  <div class="scroll">
    {#if computers.length}
      <div class="stack">
        <section>
          <h2 class="lab">{say.shell.where}</h2>
          {#each computers as it (it.id)}
            <Row device={it} near={looks.near(it.id)} title={visible(it.name)} note={note(it.id, visible(it.name))} onclick={allowed(it.id) ? () => run(() => api.openTerminal(it.id)) : undefined} />
          {/each}
        </section>
      </div>
    {:else}
      <div class="center stack">
        <Shape is="square" look="soft" size={7} alive><Icon name="terminal" size={40} weight={1.2} /></Shape>
        <p class="t2">{say.shell.none}</p>
      </div>
    {/if}
  </div>
  {#snippet foot()}{#if !computers.length}<button class="btn p" onclick={() => nav.go({ at: 'pair' })}>{say.devices.pair}</button>{/if}{/snippet}
</Step>
