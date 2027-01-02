<script lang="ts">
  // For a code that several people use: a name, and what to send.
  import { onDestroy } from 'svelte'
  import * as api from '../shared/api.ts'
  import { size, visible } from '../shared/format.ts'
  import type { Picked, Session } from '../shared/types.ts'
  import { mind, run, stopAndLeave, who } from './app.svelte.ts'
  import Icon from './Icon.svelte'
  import Step from './Step.svelte'
  import { say } from './text.ts'

  let { session }: { session: Session } = $props()
  const sends = $derived(session.kind === 'send')
  let name = $state('')
  let picked = $state<Picked[]>([])
  let choosing = $state(false)
  let gone = false
  const total = $derived(picked.reduce((sum, it) => sum + it.file.size, 0))
  const ready = $derived(name.trim() !== '' && (!sends || picked.length > 0))

  const choose = (from = api.chooseFiles) =>
    run(async () => {
      choosing = true
      try {
        const chosen = await from()
        if (!gone) picked.push(...chosen)
        else for (const it of chosen) await api.unpick(it.id)
      } finally {
        choosing = false
      }
    })
  const remove = (id: string) =>
    run(async () => {
      picked = picked.filter((it) => it.id !== id)
      await api.unpick(id)
    })
  const join = () =>
    run(() =>
      mind(total, () =>
        void run(async () => {
          await api.joinGroup(session.id, name, picked.map((it) => it.id))
          picked = []
        }),
      ),
    )
  onDestroy(() => {
    gone = true
    for (const it of picked) void api.unpick(it.id).catch(() => {})
  })
</script>

<Step title={sends ? say.join.send : say.join.get} back={() => stopAndLeave(session.id)}>
  <form class="scroll" id="join" onsubmit={(event) => { event.preventDefault(); if (ready) void join() }}>
    <div class="stack">
      <p class="t2">{(sends ? say.join.sendNote : say.join.getNote)(who(session))}</p>
      <input class="field" bind:value={name} placeholder={say.join.name} aria-label={say.join.name} maxlength="40" autocomplete="off" autocapitalize="words" spellcheck="false" enterkeyhint="done" />
      {#if sends}
        <div>
          {#each picked as it (it.id)}
            <div class="item">
              <span class="ic"><Icon name={it.file.folder ? 'folder' : 'file'} size={20} /></span>
              <div class="g">
                <p class="name">{visible(it.file.name)}</p>
                <p class="n t2">{size(it.file.size)}</p>
              </div>
              <button type="button" class="ib" aria-label={say.send.remove(visible(it.file.name))} onclick={() => remove(it.id)}><Icon name="x" size={18} /></button>
            </div>
          {/each}
          <button type="button" class="item" disabled={choosing} onclick={() => choose()}><span class="ic"><Icon name="plus" size={20} /></span><span class="g b">{choosing ? say.send.reading : picked.length ? say.send.add : say.send.choose}</span></button>
          <button type="button" class="item" disabled={choosing} onclick={() => choose(api.chooseWholeFolder)}><span class="ic"><Icon name="folder" size={20} /></span><span class="g b">{say.send.addFolder}</span></button>
        </div>
      {/if}
    </div>
  </form>
  {#snippet foot()}<button class="btn p" form="join" disabled={!ready || choosing}>{sends ? say.home.send : say.join.ask}</button>{/snippet}
</Step>
