<script lang="ts">
  import { onDestroy } from 'svelte'
  import * as api from '../shared/api.ts'
  import { size, visible } from '../shared/format.ts'
  import { deviceName, punch, run, sendPicked } from './app.svelte.ts'
  import Icon from './Icon.svelte'
  import Row from './Row.svelte'
  import Step from './Step.svelte'
  import { say } from './text.ts'

  let { to }: { to?: string } = $props()
  let choosing = $state(false)
  const files = $derived(punch.picked)
  const total = $derived(files.reduce((sum, it) => sum + it.file.size, 0))

  const choose = () =>
    run(async () => {
      choosing = true
      try {
        punch.picked.push(...(await api.chooseFiles()))
      } finally {
        choosing = false
      }
    })

  const remove = (id: string) =>
    run(async () => {
      punch.picked = punch.picked.filter((it) => it.id !== id)
      await api.unpick(id)
    })

  // Leaving without sending forgets the files, also with the back gesture, or
  // they would go to whoever is chosen next. What was sent is not in there.
  onDestroy(() => {
    for (const it of punch.picked) void api.unpick(it.id)
    punch.picked = []
  })
</script>

<Step title={files.length ? say.send.many(files.length) : say.send.title}>
  <div class="scroll">
    <div class="stack">
      {#if choosing}
        <p role="status">{say.send.reading}</p>
      {:else if !files.length}
        <p>{say.send.empty}</p>
      {:else}
        <div>
          {#each files as it (it.id)}
            <div class="item">
              <Icon name="file" />
              <div class="g">
                <p class="name">{visible(it.file.name)}</p>
                <p class="n t2">{size(it.file.size)}</p>
              </div>
              <button class="ib" aria-label={say.send.remove(visible(it.file.name))} onclick={() => remove(it.id)}><Icon name="x" size={20} /></button>
            </div>
          {/each}
        </div>
        {#if files.length > 1}<p class="t2">{say.send.total(size(total))}</p>{/if}
        <button class="btn s" onclick={choose}><Icon name="plus" size={20} />{say.send.add}</button>
        {#if !to && punch.devices.length}
          <h2 class="lab">{say.send.to}</h2>
          <div>
            {#each punch.devices as it (it.id)}
              <Row icon={it.platform === 'android' ? 'phone' : 'devices'} title={visible(it.name)} onclick={() => sendPicked({ with: 'device', id: it.id })} />
            {/each}
          </div>
        {/if}
      {/if}
    </div>
  </div>
  {#snippet foot()}
    {#if !files.length}
      <button class="btn p" disabled={choosing} onclick={choose}>{say.send.choose}</button>
    {:else if to}
      <button class="btn p" onclick={() => sendPicked({ with: 'device', id: to })}>{say.send.toDevice(deviceName(to))}</button>
    {:else}
      <button class="btn p" onclick={() => sendPicked({ with: 'code' })}>{punch.devices.length ? say.send.someoneElse : say.send.code}</button>
    {/if}
  {/snippet}
</Step>
