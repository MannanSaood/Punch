<script lang="ts">
  import Shape from '../shared/alive/Shape.svelte'
  import { visible } from '../shared/format.ts'
  import { here, punch } from './app.svelte.ts'
  import Icon from './Icon.svelte'
  import { Looks } from './look.svelte.ts'
  import { nav } from './nav.svelte.ts'
  import Row from './Row.svelte'
  import Step from './Step.svelte'
  import { say } from './text.ts'

  const looks = new Looks()
  $effect(() => looks.watch(() => [], false))
  const near = (id: string) => looks.online?.includes(id) ?? false
  const status = (id: string) => (!looks.online ? say.devices.looking : near(id) ? say.devices.reachable : say.devices.away)
</script>

<Step title={say.devices.title}>
  <div class="scroll">
    {#if punch.devices.length}
      <div>
        {#each punch.devices as it (it.id)}
          <Row device={it} near={near(it.id)} title={visible(it.name)} note={status(it.id)} onclick={() => nav.go({ at: 'device', id: it.id })} />
        {/each}
      </div>
    {:else}
      <div class="center stack">
        <Shape is={here.form} look="soft" size={7} alive><Icon name="devices" size={40} weight={1.2} /></Shape>
        <p class="t2">{say.devices.empty}</p>
      </div>
    {/if}
  </div>
  {#snippet foot()}<button class="btn p" onclick={() => nav.go({ at: 'pair' })}>{say.devices.pair}</button>{/snippet}
</Step>
