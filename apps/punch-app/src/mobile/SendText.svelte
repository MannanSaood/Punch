<script lang="ts">
  // Text or a link that another app shared. It only goes to paired devices.
  import { untrack } from 'svelte'
  import * as api from '../shared/api.ts'
  import { visible } from '../shared/format.ts'
  import { punch, start } from './app.svelte.ts'
  import Icon from './Icon.svelte'
  import { Looks } from './look.svelte.ts'
  import { nav } from './nav.svelte.ts'
  import Row from './Row.svelte'
  import Step from './Step.svelte'
  import { say } from './text.ts'

  const looks = new Looks()
  $effect(() => looks.watch(() => [], false))
  const text = $derived(punch.offered)

  // Leaving without sending forgets it, also with the back gesture. Whoever pairs
  // a device first comes back.
  $effect(() => () => {
    if (untrack(() => nav.now.at) === 'pair') return
    const left = untrack(() => punch.offered)
    if (left) void api.forgetOffered(left.id)
  })
</script>

<Step title={text?.link ? say.text.link : say.text.title}>
  <div class="scroll">
    <div class="stack">
      {#if text}
        <div class="item"><span class="ic"><Icon name={text.link ? 'link' : 'clipboard'} size={20} /></span><span class="g name">{text.link ? visible(text.link) : say.text.lines(text.lines)}</span></div>
        {#if punch.devices.length}
          <section>
            <h2 class="lab">{say.send.to}</h2>
            {#each punch.devices as it (it.id)}
              <Row device={it} near={looks.near(it.id)} title={visible(it.name)} note={looks.reach(it.id)} onclick={() => start(() => api.sendOffered(text.id, it.id))} />
            {/each}
          </section>
          <p class="n t2">{say.text.note}</p>
        {:else}
          <p class="t2">{say.text.nobody}</p>
        {/if}
      {:else}
        <p class="t2">{say.text.gone}</p>
      {/if}
    </div>
  </div>
  {#snippet foot()}
    {#if text && !punch.devices.length}<button class="btn p" onclick={() => nav.go({ at: 'pair' })}>{say.devices.pair}</button>{/if}
  {/snippet}
</Step>
