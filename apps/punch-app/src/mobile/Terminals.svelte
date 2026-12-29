<script lang="ts">
  import * as api from '../shared/api.ts'
  import { visible } from '../shared/format.ts'
  import { punch, run } from './app.svelte.ts'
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
    return view.permissions.includes('terminal') ? say.terminals.asks : say.terminals.denied(name)
  }
</script>

<Step title={say.terminals.title}>
  <div class="scroll">
    {#if computers.length}
      <p class="t2" style="margin-bottom:8px">{say.terminals.text}</p>
      {#each computers as it (it.id)}
        <Row icon={allowed(it.id) ? 'devices' : 'lock'} title={visible(it.name)} note={note(it.id, visible(it.name))} onclick={allowed(it.id) ? () => run(() => api.openTerminal(it.id)) : undefined} />
      {/each}
    {:else}
      <div class="center"><p>{say.terminals.empty}</p></div>
    {/if}
  </div>
  {#snippet foot()}<button class="btn" onclick={() => nav.go({ at: 'pair' })}>{say.terminals.pair}</button>{/snippet}
</Step>
