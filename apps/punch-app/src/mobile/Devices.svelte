<script lang="ts">
  import { visible } from '../shared/format.ts'
  import { punch } from './app.svelte.ts'
  import { Looks } from './look.svelte.ts'
  import { nav } from './nav.svelte.ts'
  import Row from './Row.svelte'
  import Step from './Step.svelte'
  import { say } from './text.ts'

  const looks = new Looks()
  $effect(() => looks.watch(() => [], false))
  const status = (id: string) =>
    !looks.online ? say.devices.looking : looks.online.includes(id) ? say.devices.reachable : say.devices.away
</script>

<Step title={say.devices.title}>
  <div class="scroll">
    {#if punch.devices.length}
      <p class="t2" style="margin-bottom:8px">{say.devices.text}</p>
      {#each punch.devices as it (it.id)}
        <Row icon={it.platform === 'android' ? 'phone' : 'devices'} title={visible(it.name)} note={status(it.id)} onclick={() => nav.go({ at: 'device', id: it.id })} />
      {/each}
    {:else}
      <div class="center"><p>{say.devices.empty}</p></div>
    {/if}
  </div>
  {#snippet foot()}<button class="btn p" onclick={() => nav.go({ at: 'pair' })}>{say.devices.pair}</button>{/snippet}
</Step>
