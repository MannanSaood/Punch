<script lang="ts">
  // TVs that could show this phone, here and near paired devices.
  import { onMount } from 'svelte'
  import Shape from '../shared/alive/Shape.svelte'
  import * as api from '../shared/api.ts'
  import type { Tv } from '../shared/types.ts'
  import { start } from './app.svelte.ts'
  import Icon from './Icon.svelte'
  import Row from './Row.svelte'
  import Step from './Step.svelte'
  import { say } from './text.ts'

  const PAUSE = 4000
  let all = $state.raw<Tv[]>([])
  let looked = $state(0)
  // In which round each one answered last. One answer can be lost.
  const answered = new Map<string, number>()

  onMount(() => {
    let here = true
    void (async () => {
      while (here) {
        const found = document.hidden ? [] : await api.findTvs().catch(() => [])
        if (!here) return
        if (!document.hidden) {
          looked += 1
          for (const { id } of found) answered.set(id, looked)
          // New ones come last, so that nothing moves under the finger.
          const old = all.filter(({ id }) => looked - answered.get(id)! < 3)
          all = [...old, ...found.filter(({ id }) => !old.some((it) => it.id === id))]
        }
        await new Promise((done) => setTimeout(done, PAUSE))
      }
    })()
    return () => (here = false)
  })

  let busy = $state(false)
  const show = async (id: string) => {
    busy = true
    await start(() => api.showOnTv(id))
    busy = false
  }
</script>

<Step title={say.tv.title}>
  <div class="scroll">
    {#if all.length}
      <div>
        {#each all as it (it.id)}
          <Row icon="cast" title={it.name} note={it.through ? say.tv.through(it.through) : it.model === it.name ? '' : it.model} disabled={busy} onclick={() => show(it.id)} />
        {/each}
      </div>
    {:else}
      <div class="center stack">
        <Shape turns={['circle', 'flower', 'clover']} each={1.6} look="soft" size={7}><Icon name="cast" size={40} weight={1.2} /></Shape>
        <p class="large" role="status">{looked > 1 ? say.tv.none : say.tv.looking}</p>
        {#if looked > 1}<p class="t2">{say.tv.noneNote}</p>{/if}
      </div>
    {/if}
  </div>
</Step>
