<script lang="ts">
  // Stays on the screen while somebody controls this computer and nobody can see
  // the window that says so. It has no way to be closed except to stop them.
  import { onMount } from 'svelte'
  import { sign } from '../shared/api.ts'
  import type { Sign } from '../shared/types.ts'
  import { KILL } from './desk.svelte.ts'
  import './desktop.css'
  import Name from './Name.svelte'
  import './scale.ts'
  import { duration } from './words.ts'

  let it = $state<Sign>()
  let now = $state(Date.now())
  let failed = $state(false)
  let content = $state<HTMLElement>()

  onMount(() => {
    const look = async () => {
      now = Date.now()
      // The window becomes as high as the text needs.
      it = await sign.read(Math.ceil(content?.offsetHeight ?? 0)).catch(() => it)
    }
    void look()
    const timer = setInterval(look, 1000)
    return () => clearInterval(timer)
  })

  const act = (work: () => Promise<void>) => async () => {
    failed = await work().then(() => false, () => true)
  }
</script>

<main class="host"><div class="all" bind:this={content}>
  <h1 class="sr">Someone controls this computer</h1>
  <div class="who">
    {#each it?.controls ?? [] as { name, since }, index (index)}
      <p><i class="dot"></i><span><Name text={name || 'Somebody'} /> controls this computer</span>
        <span>{duration((now - Date.parse(since)) / 1000)}</span></p>
    {/each}
  </div>
  <div class="buttons">
    <button onclick={act(sign.stop)}>Stop</button>
    <button onclick={act(sign.open)}>Open Punch</button>
    {#if it?.shortcut === 'works'}<kbd>{KILL}</kbd>{/if}
  </div>
  {#if it?.shortcut === 'taken'}<p>{KILL} is used by another program. Stop it here.</p>{/if}
  {#if failed}<p role="alert">That did not work. Open Punch and stop it there.</p>{/if}
</div></main>

<style>
  main { display: block; height: 100%; overflow: auto; padding: 0; border-radius: 0; }
  .all { display: grid; gap: 0.5rem; padding: 0.75rem; }
  .who p { display: flex; gap: 0.5rem; align-items: baseline; }
  .who p > :global(span:nth-child(2)) { flex: 1; min-width: 0; }
  .who :global(.name) { overflow-wrap: anywhere; }
  .buttons { gap: 0.5rem; }
</style>
