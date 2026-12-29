<script lang="ts">
  // The only page that can approve anything. It shows what Rust wrote, as text,
  // and nothing else runs here.
  import { onMount } from 'svelte'
  import { problem, question } from '../shared/api.ts'
  import type { Sheet } from '../shared/types.ts'

  let sheet = $state<Sheet>()
  let chosen = $state<boolean[]>([])
  let error = $state('')
  // Whoever was about to click something else must not accept this. Rust refuses
  // answers that come faster than anybody can read, too.
  let ready = $state(false)
  let decline = $state<HTMLButtonElement>()
  let accept = $state<HTMLButtonElement>()

  onMount(async () => {
    try {
      sheet = await question.read()
      chosen = sheet.choices.map((it) => it.chosen)
      setTimeout(() => (ready = true), 700)
    } catch (it) {
      error = problem(it).message
    }
  })

  $effect(() => {
    if (sheet) (sheet.careful ? decline : accept)?.focus()
  })

  async function answer(yes: boolean) {
    try {
      // The window closes by itself after that.
      await question.answer(yes, chosen.flatMap((it, index) => (it ? [index] : [])))
    } catch (it) {
      error = problem(it).message
    }
  }

  function key(event: KeyboardEvent) {
    if (event.key === 'Escape') void answer(false)
  }
</script>

<svelte:window onkeydown={key} />

{#if sheet}
  <main aria-labelledby="title">
    <h1 id="title" class="name">{sheet.title}</h1>
    {#if sheet.words.length}
      <ol class="words">
        {#each sheet.words as word}<li>{word}</li>{/each}
      </ol>
    {/if}
    {#each sheet.choices as choice, index}
      <label class="choice">
        <input type="checkbox" bind:checked={chosen[index]} />
        <span>
          <b class={["name", { warn: choice.careful }]}>{choice.text}</b>
          <span class="detail note">{choice.detail}</span>
        </span>
      </label>
    {/each}
    {#each sheet.lines as line}<p class="name">{line}</p>{/each}
    {#if sheet.warning}<p class="box warn">{sheet.warning}</p>{/if}
    {#if error}<p role="alert">{error}</p>{/if}
    <div class="answers">
      <button bind:this={decline} class={{ main: sheet.careful }} onclick={() => answer(false)}>{sheet.no}</button>
      <button
        bind:this={accept}
        aria-disabled={!ready}
        class={sheet.careful ? 'warn' : 'main'}
        onclick={() => ready && answer(true)}>{sheet.yes}</button>
    </div>
  </main>
{:else if error}
  <p role="alert">{error}</p>
{/if}

<style>
  main { display: flex; flex-direction: column; gap: 1rem; padding: 1.5rem; }
  .words { display: grid; gap: 0.5rem; padding-left: 2.5rem; font-size: 1.5rem; font-weight: 700; }
  .choice { display: flex; gap: 0.75rem; align-items: start; }
  .choice input { min-height: 1.25rem; width: 1.25rem; flex: none; }
  .detail { display: block; white-space: pre-line; overflow-wrap: anywhere; }
  .box { border: 1px solid var(--warn); padding: 0.75rem; }
  .answers { display: flex; flex-wrap: wrap; gap: 0.75rem; }
</style>
