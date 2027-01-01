<script lang="ts">
  // Shows this computer on a TV: one thing at a time, and nothing that is not
  // needed for it. Closing the window ends it.
  import { onMount } from 'svelte'
  import { formOf } from '../../shared/alive/body.ts'
  import Shape from '../../shared/alive/Shape.svelte'
  import { problem, tv } from '../../shared/api.ts'
  import type { Tv, TvNow } from '../../shared/types.ts'
  import '../desktop.css'
  import Cog from '../Cog.svelte'
  import Icon from '../Icon.svelte'
  import '../scale.ts'
  import { sentence } from '../words.ts'
  import { Cast, choose, offer } from './cast.ts'

  type Stage =
    | { is: 'look' }
    | { is: 'start'; to: Tv }
    | { is: 'unsure'; to: Tv; stream: MediaStream }
    | { is: 'shows'; to: Tv; cast: Cast }

  let stage = $state.raw<Stage>({ is: 'look' })
  let all = $state.raw<Tv[]>([])
  let looked = $state(0)
  // In which round each one answered last. One answer can be lost.
  const answered = new Map<string, number>()
  let looking = 0
  const PAUSE = 4000
  let said = $state('')
  let title = $state<HTMLElement>()

  // Whoever uses the keyboard goes on at what is new.
  $effect(() => {
    if (stage.is !== 'look') title?.focus()
  })

  async function look() {
    const mine = ++looking
    for (;;) {
      const found = await tv.find().catch(() => [])
      if (stage.is !== 'look' || mine !== looking) return
      looked += 1
      for (const { id } of found) answered.set(id, looked)
      // New ones come last, so that nothing moves under the pointer.
      const here = all.filter(({ id }) => looked - answered.get(id)! < 3)
      all = [...here, ...found.filter(({ id }) => !here.some((it) => it.id === id))]
      await new Promise((done) => setTimeout(done, PAUSE))
      if (stage.is !== 'look' || mine !== looking) return
    }
  }
  onMount(() => void look())

  function back(why = '') {
    said = why
    stage = { is: 'look' }
    void look()
  }

  const ENDS: Record<NonNullable<TvNow['end']> | 'failed', string> = {
    stopped: '',
    there: 'It was ended at the TV.',
    lost: 'The TV does not answer any more.',
    failed: 'This computer cannot prepare the pictures.',
  }

  async function start(to: Tv) {
    said = ''
    stage = { is: 'start', to }
    // Both at once: the system asks what to show, and that takes a while.
    const connecting = tv.connect(to.id).then((real) => ({ real }), (error) => ({ error }))
    let stream: MediaStream
    try {
      stream = await choose()
    } catch (error) {
      await connecting
      void tv.stop()
      // Somebody who chose nothing knows that.
      return back((error as Error).name === 'NotAllowedError' ? '' : 'This computer cannot show its screen.')
    }
    const connected = await connecting
    if ('error' in connected) return failed(stream, connected.error)
    if (connected.real) return show(to, stream, false)
    stage = { is: 'unsure', to, stream }
  }

  async function show(to: Tv, stream: MediaStream, sure: boolean) {
    stage = { is: 'start', to }
    try {
      const chosen = await tv.start(await offer(stream), sure)
      stage = { is: 'shows', to, cast: new Cast(stream, chosen, (why) => back(ENDS[why ?? 'stopped'])) }
    } catch (error) {
      failed(stream, error)
    }
  }

  function failed(stream: MediaStream, error: unknown) {
    for (const it of stream.getTracks()) it.stop()
    void tv.stop()
    back(sentence(problem(error).message))
  }

  function leave(stream: MediaStream) {
    for (const it of stream.getTracks()) it.stop()
    void tv.stop()
    back()
  }
</script>

<main>
  {#if stage.is === 'look' && !all.length}
    <Shape turns={['circle', 'flower', 'clover']} each={1.6} size={11} look="soft"><Icon name="cast" /></Shape>
    <h1>{looked > 1 ? 'No TV found yet' : 'Looking for TVs'}</h1>
    {#if looked > 1}<p class="lead">Turn it on, in the same Wi-Fi. It needs Google Cast, as Chromecast and Google TV have.</p>{/if}
  {:else if stage.is === 'look'}
    <h1>Show on a TV</h1>
    <ul class="tiles fill">
      {#each all as it (it.id)}
        <li>
          <button class="tile" onclick={() => start(it)}>
            <Shape is={formOf(it.name)} size={9}><Icon name="cast" /></Shape>
            <span class="name">{it.name}</span>
            {#if it.through}<span class="note">Through {it.through}</span>{:else if it.model !== it.name}<span class="note">{it.model}</span>{/if}
          </button>
        </li>
      {/each}
    </ul>
  {:else if stage.is === 'start'}
    <Shape turns={['circle', 'flower', 'clover']} each={0.9} size={11} look="soft"><Icon name="cast" /></Shape>
    <h1 tabindex="-1" bind:this={title}>{stage.to.name}</h1>
    <p class="lead">Starting</p>
  {:else if stage.is === 'unsure'}
    {const { to, stream } = $derived(stage)}
    <h1 tabindex="-1" bind:this={title}>Is this really your TV?</h1>
    <p class="lead">“{to.name}” could not prove that it is a TV with Google Cast. Somebody in {to.through ? 'its' : 'this'} network could pretend to be one, and would see your screen.</p>
    <div class="buttons">
      <button class="main" onclick={() => leave(stream)}>Do not show</button>
      <button class="warn" onclick={() => show(to, stream, true)}>Show anyway</button>
    </div>
  {:else}
    {const { to, cast } = $derived(stage)}
    <Cog size={12} look="light"><Icon name="cast" /></Cog>
    <h1 tabindex="-1" bind:this={title}>{to.name}</h1>
    <p class="lead">Shows your screen, also messages that come in.</p>
    <div class="buttons"><button class="main" onclick={() => cast.stop()}>Stop</button></div>
  {/if}
  {#if said && stage.is === 'look'}<p class="lead" role="status">{said}</p>{/if}
</main>

<style>
  main { --unit: min(1rem, 5.5vmin); height: 100%; overflow: auto; padding: 2rem 1.5rem; display: grid; grid-template-columns: minmax(0, 1fr); justify-items: center; align-content: safe center; gap: 1rem; text-align: center; }
  h1 { overflow-wrap: anywhere; }
  .lead { max-width: 24rem; text-wrap: balance; }
  .tiles { --least: 11rem; margin-top: 0.5rem; }
  .buttons { justify-content: center; margin-top: 0.5rem; }
  .buttons > button { min-height: 3rem; padding-inline: 1.5rem; border-radius: 1.5rem; }
</style>
