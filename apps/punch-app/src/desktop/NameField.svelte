<script lang="ts">
  // What a paired device is called on this computer.
  import { renameDevice } from '../shared/api.ts'
  import { visible } from '../shared/format.ts'
  import { useDesk } from './desk.svelte.ts'

  let { id, name, done }: { id: string; name: string; done?: () => void } = $props()
  const desk = useDesk()
  // svelte-ignore state_referenced_locally
  let text = $state(name)
  let field = $state<HTMLInputElement>()
  $effect(() => {
    if (done) field?.select()
  })

  async function save(event: SubmitEvent) {
    event.preventDefault()
    const saved = await desk.run(async () => {
      if (text !== name) await renameDevice(id, text)
      await desk.punch.loadDevices()
      return true
    })
    if (!saved) return
    desk.tell('Name saved.')
    done?.()
  }
  function keyed(event: KeyboardEvent) {
    if (event.key !== 'Escape' || !done) return
    // Otherwise it leaves the page.
    event.stopPropagation()
    done()
  }
</script>

{#if done}
  <form class="alone" onsubmit={save}>
    <h1 class="sr" id="title" tabindex="-1">Your name for it</h1>
    <input class="input" aria-labelledby="title" bind:this={field} bind:value={text} onkeydown={keyed} autocomplete="off" spellcheck="false" placeholder="Like My phone" aria-describedby="given-about" />
    <p class="note" id="given-about">Only you see this name.</p>
    <div class="buttons"><button class="main large">Save</button><button class="large" type="button" onclick={done}>Cancel</button></div>
  </form>
{:else}
  <form class="field" onsubmit={save}>
    <label for="given-name">Your name for it</label>
    <div class="line">
      <input class="input" id="given-name" bind:value={text} autocomplete="off" spellcheck="false" placeholder="Like My phone" aria-describedby="given-about" />
      {#if visible(text) !== visible(name)}<button class="main">Save</button>{/if}
    </div>
    <p class="note" id="given-about">Only you see this name.</p>
  </form>
{/if}

<style>
  .line { display: flex; flex-wrap: wrap; gap: 0.5rem; }
  .line input { flex: 1 1 9rem; width: 0; min-width: 0; }
  .alone { display: grid; grid-template-columns: minmax(0, 1fr); gap: 0.75rem; width: 100%; max-width: 20rem; text-align: center; }
  .alone input { width: 100%; text-align: center; font-size: 1.25rem; }
  .alone .buttons { justify-content: center; }
</style>
