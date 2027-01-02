<script lang="ts">
  import { onDestroy } from 'svelte'
  import * as api from '../shared/api.ts'
  import Shape from '../shared/alive/Shape.svelte'
  import { size, visible } from '../shared/format.ts'
  import type { Target } from '../shared/types.ts'
  import { deviceName, handOutPicked, punch, run, sendPicked, sendPickedTo } from './app.svelte.ts'
  import Icon from './Icon.svelte'
  import { Looks } from './look.svelte.ts'
  import Row from './Row.svelte'
  import Step from './Step.svelte'
  import { say } from './text.ts'

  let { to }: { to?: string } = $props()
  const looks = new Looks()
  $effect(() => looks.watch(() => [], false))

  /** With one paired device, a tap sends. With more of them, it ticks. */
  const several = $derived(punch.devices.length > 1)
  let ticked = $state<string[]>([])
  const chosen = $derived(ticked.filter((id) => punch.devices.some((it) => it.id === id)))
  const tick = (id: string) => (ticked = ticked.includes(id) ? ticked.filter((it) => it !== id) : [...ticked, id])

  let choosing = $state(false)
  let gone = false
  const files = $derived(punch.picked)
  const folders = $derived(files.some((it) => it.file.folder))
  const total = $derived(files.reduce((sum, it) => sum + it.file.size, 0))

  const choose = (from = api.chooseFiles) =>
    run(async () => {
      choosing = true
      try {
        const chosen = await from()
        if (!gone) punch.picked.push(...chosen)
        // Reading a folder takes a while, and this may be for somebody else now.
        else for (const it of chosen) await api.unpick(it.id)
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
    gone = true
    for (const it of punch.picked) void api.unpick(it.id)
    punch.picked = []
  })
</script>

<Step title={files.length ? (folders ? say.send.items : say.send.many)(files.length) : say.send.title} two={!files.length}>
  <div class="scroll">
    <div class={['stack', { center: !files.length }]}>
      {#if !files.length}
        <Shape is="cookie" turns={choosing ? ['cookie', 'gem', 'sun', 'pill'] : undefined} size={7} look={choosing ? 'full' : 'soft'} alive><Icon name="file" size={40} weight={1.2} /></Shape>
        <p class="t2" role={choosing ? 'status' : undefined}>{choosing ? say.send.reading : say.send.empty}</p>
      {:else}
        <div>
          {#each files as it (it.id)}
            <div class="item">
              <span class="ic"><Icon name={it.file.folder ? 'folder' : 'file'} size={20} /></span>
              <div class="g">
                <p class="name">{visible(it.file.name)}</p>
                <p class="n t2">{it.file.folder ? `${say.send.inside(it.file.folder.files)}, ` : ''}{size(it.file.size)}</p>
                {#if it.file.folder?.left_out}<p class="n t2">{say.send.leftOut(it.file.folder.left_out)}</p>{/if}
              </div>
              <button class="ib" aria-label={say.send.remove(visible(it.file.name))} onclick={() => remove(it.id)}><Icon name="x" size={18} /></button>
            </div>
          {/each}
          <button class="item" onclick={() => choose()}><span class="ic"><Icon name="plus" size={20} /></span><span class="g b">{say.send.add}</span>{#if files.length > 1}<span class="n t2">{size(total)}</span>{/if}</button>
          <button class="item" onclick={() => choose(api.chooseWholeFolder)}><span class="ic"><Icon name="folder" size={20} /></span><span class="g b">{say.send.addFolder}</span></button>
        </div>
      {/if}
      {#if !to && files.length && punch.devices.length}
        <section>
          <h2 class="lab">{say.send.to}</h2>
          {#each punch.devices as it (it.id)}
            <Row device={it} near={looks.near(it.id)} title={visible(it.name)} note={looks.reach(it.id)} ticked={several ? chosen.includes(it.id) : undefined} onclick={() => (several ? tick(it.id) : sendPickedTo([it.id]))} />
          {/each}
        </section>
      {/if}
    </div>
  </div>
  {#snippet foot()}
    {#if !files.length}
      <button class="btn" disabled={choosing} onclick={() => choose(api.chooseWholeFolder)}>{say.send.folder}</button>
      <button class="btn p" disabled={choosing} onclick={() => choose()}>{say.send.choose}</button>
    {:else if to}
      <button class="btn p" onclick={() => sendPickedTo([to])}>{say.send.toDevice(deviceName(to))}</button>
    {:else if chosen.length}
      <button class="btn p" onclick={() => sendPickedTo(chosen)}>{chosen.length === 1 ? say.send.toDevice(deviceName(chosen[0]!)) : say.send.toSeveral(chosen.length)}</button>
    {:else}
      <button class="btn p" onclick={() => sendPicked({ with: 'code' })}>{punch.devices.length ? say.send.someoneElse : say.send.code}</button>
      <button class="btn quiet" onclick={handOutPicked}>{say.group.handOutShort}</button>
    {/if}
  {/snippet}
</Step>
