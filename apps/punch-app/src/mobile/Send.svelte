<script lang="ts">
  // Everything that somebody gives to another device: files, a chat or a port.
  // The other side needs only one place for all of them, which is "Receive".
  import { onDestroy } from 'svelte'
  import * as api from '../shared/api.ts'
  import Shape from '../shared/alive/Shape.svelte'
  import { size, visible } from '../shared/format.ts'
  import type { Target } from '../shared/types.ts'
  import { deviceName, punch, run, sendPicked, start } from './app.svelte.ts'
  import Icon, { type IconName } from './Icon.svelte'
  import { Looks } from './look.svelte.ts'
  import type { Mode } from './nav.svelte.ts'
  import Row from './Row.svelte'
  import Step from './Step.svelte'
  import { say } from './text.ts'

  let { to, mode = 'files' }: { to?: string; mode?: Mode } = $props()
  // svelte-ignore state_referenced_locally
  let what = $state<Mode>(mode)
  const modes: [Mode, IconName][] = [['files', 'file'], ['chat', 'chat'], ['port', 'port']]
  const looks = new Looks()
  $effect(() => looks.watch(() => [], false))
  const near = (id: string) => looks.online?.includes(id) ?? false
  const reach = (id: string) => (!looks.online ? say.devices.looking : near(id) ? say.devices.reachable : say.devices.away)

  // ─── Files ───

  let choosing = $state(false)
  const files = $derived(punch.picked)
  const total = $derived(files.reduce((sum, it) => sum + it.file.size, 0))

  const choose = () =>
    run(async () => {
      choosing = true
      try {
        punch.picked.push(...(await api.chooseFiles()))
        what = 'files'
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

  // ─── A port ───

  let typed = $state('8080')
  const port = $derived(/^\d{1,5}$/.test(typed) ? Number(typed) : 0)
  const good = $derived(port >= 1 && port <= 65535)

  // ─── To whom ───

  function give(target: Target) {
    if (what === 'files') void sendPicked(target)
    else if (what === 'chat') void start(() => api.chat(target), 'list')
    else void start(() => api.sharePort({ port, protocol: 'tcp', to: target }))
  }
  // Others may not use ports of this phone at all until that is turned on.
  const able = $derived(what === 'port' ? punch.devices.filter((it) => it.permissions.includes('ports')) : punch.devices)
  const ready = $derived(what === 'files' ? files.length > 0 : what === 'chat' || good)
</script>

<Step title={what === 'files' && files.length ? say.send.many(files.length) : say.send.title}>
  {#if !to}
    <div class="modes" role="group" aria-label={say.send.what}>
      {#each modes as [it, icon] (it)}
        <button aria-pressed={what === it} onclick={() => (what = it)}><Icon name={icon} size={18} />{say.send.modes[it]}</button>
      {/each}
    </div>
  {/if}
  <div class="scroll">
    <div class={['stack', { center: what === 'files' && !files.length }]}>
      {#if what === 'files' && !files.length}
        <Shape is="cookie" turns={choosing ? ['cookie', 'gem', 'sun', 'pill'] : undefined} size={7} look={choosing ? 'full' : 'soft'} alive><Icon name="file" size={40} weight={1.2} /></Shape>
        <p class="t2" role={choosing ? 'status' : undefined}>{choosing ? say.send.reading : say.send.empty}</p>
      {:else if what === 'files'}
        <div>
          {#each files as it (it.id)}
            <div class="item">
              <span class="ic"><Icon name="file" size={20} /></span>
              <div class="g">
                <p class="name">{visible(it.file.name)}</p>
                <p class="n t2">{size(it.file.size)}</p>
              </div>
              <button class="ib" aria-label={say.send.remove(visible(it.file.name))} onclick={() => remove(it.id)}><Icon name="x" size={18} /></button>
            </div>
          {/each}
          <button class="item" onclick={choose}><span class="ic"><Icon name="plus" size={20} /></span><span class="g b">{say.send.add}</span>{#if files.length > 1}<span class="n t2">{size(total)}</span>{/if}</button>
        </div>
      {:else if what === 'port'}
        <div class="panel stack near">
          <p class="b" id="which">{say.ports.which}</p>
          <input class="field" inputmode="numeric" maxlength="5" autocomplete="off" bind:value={typed} aria-label={say.ports.field} aria-invalid={!good} />
          {#if !good}<p role="alert">{say.ports.range}</p>{/if}
          <p class="n t2">{say.ports.codeNote}</p>
        </div>
      {/if}
      {#if !to && ready && able.length}
        <section>
          <h2 class="lab">{say.send.to}</h2>
          {#each able as it (it.id)}
            <Row device={it} near={near(it.id)} title={visible(it.name)} note={reach(it.id)} onclick={() => give({ with: 'device', id: it.id })} />
          {/each}
        </section>
      {/if}
      {#if what === 'chat'}
        <p class="n t2 mid-text">{say.chat.private}</p>
      {/if}
    </div>
  </div>
  {#snippet foot()}
    {#if what === 'files' && !files.length}
      <button class="btn p" disabled={choosing} onclick={choose}>{say.send.choose}</button>
    {:else if to}
      <button class="btn p" onclick={() => give({ with: 'device', id: to })}>{say.send.toDevice(deviceName(to))}</button>
    {:else}
      <button class="btn p" disabled={!ready} onclick={() => give({ with: 'code' })}>{able.length ? say.send.someoneElse : say.send.code}</button>
    {/if}
  {/snippet}
</Step>
