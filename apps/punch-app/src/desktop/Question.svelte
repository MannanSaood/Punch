<script lang="ts">
  // The only page that can approve anything. It shows what Rust wrote, as text,
  // and nothing else runs here.
  import { onMount } from 'svelte'
  import { problem, question } from '../shared/api.ts'
  import type { Sheet } from '../shared/types.ts'
  import './desktop.css'
  import More from './More.svelte'
  import './scale.ts'
  import { sentence } from './words.ts'

  let sheet = $state<Sheet>()
  let chosen = $state<boolean[]>([])
  let error = $state('')
  // With only one, "yes" is about that one. There is nothing to choose.
  const single = $derived(sheet?.choices.length === 1 && sheet.choices[0]!.chosen)
  // Whoever was about to click something else must not accept this. So the
  // time starts again whenever this window gets in front of another one.
  let ready = $state(false)
  let timer: ReturnType<typeof setTimeout> | undefined
  let title = $state<HTMLElement>()

  onMount(async () => {
    try {
      sheet = await question.read()
      chosen = sheet.choices.map((it) => it.chosen)
    } catch (it) {
      error = problem(it).message
    }
  })

  // Not a button: whoever is typing must not answer this with a space.
  $effect(() => title?.focus())
  $effect(() => {
    if (sheet && document.hasFocus()) front()
  })

  function front() {
    behind()
    timer = setTimeout(() => (ready = true), 700)
  }

  function behind() {
    clearTimeout(timer)
    ready = false
  }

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

<svelte:window onkeydown={key} onfocus={front} onblur={behind} />

{#if sheet}
  <div class="sheet">
    <main aria-labelledby="title" class={{ careful: sheet.careful }}>
      <h1 id="title" class="name" tabindex="-1" bind:this={title}>{sheet.title}</h1>
      {#if sheet.warning}<p class="box warned"><b class="warn">{sheet.warning}</b></p>{/if}
      {#if sheet.words.length}
        <ol class="words">
          {#each sheet.words as word, index (index)}<li>{word}</li>{/each}
        </ol>
      {/if}
      {#if sheet.choices.length}
        <div class="rows">
          {#each sheet.choices as choice, index (index)}
            {#snippet about()}
              <span>
                <b class={['name', { warn: choice.careful }]}>{choice.text}</b>
                <span class="detail note">{choice.detail}</span>
              </span>
            {/snippet}
            {#if single}<p class="choice">{@render about()}</p>
            {:else}<label class="choice"><input type="checkbox" bind:checked={chosen[index]} />{@render about()}</label>{/if}
          {/each}
        </div>
      {/if}
      {#each sheet.lines as line, index (index)}<p class="name line">{line}</p>{/each}
      {#if sheet.details.length}
        <More>{#each sheet.details as line, index (index)}<p class="name line note">{line}</p>{/each}</More>
      {/if}
      {#if error}<p role="alert">{sentence(error)}</p>{/if}
      <div class="buttons">
        <button class={{ main: sheet.careful }} onclick={() => answer(false)}>{sheet.no}</button>
        <button
          aria-disabled={!ready}
          class={sheet.careful ? 'warn' : 'main'}
          onclick={() => ready && answer(true)}>{sheet.yes}</button>
      </div>
    </main>
  </div>
{:else if error}
  <p class="sheet" role="alert">{sentence(error)}</p>
{/if}

<style>
  /* Calm and plain: nothing here moves, and nothing is behind the text. */
  .sheet { height: 100%; overflow: auto; padding: 1.5rem; }
  main { display: grid; gap: 1rem; align-content: start; }
  h1 { font: 700 1.375rem/1.3 var(--sans); letter-spacing: 0; }
  .words { display: grid; gap: 0.1875rem; counter-reset: word; border-radius: 1.25rem; overflow: clip; }
  .words li { counter-increment: word; padding: 0.625rem 1.125rem; border-radius: 0.375rem; background: var(--card); font: 700 1.5rem/1.3 var(--mono); }
  .words li::before { content: counter(word); display: inline-block; width: 2rem; font: 400 0.9375rem var(--sans); color: var(--text-2); }
  .choice { display: flex; gap: 0.875rem; align-items: start; padding: 0.75rem 1.125rem; border-radius: 0.375rem; background: var(--card); }
  label.choice:hover { background: var(--raised); }
  .choice:has(:focus-visible) { outline: 2px solid var(--text); outline-offset: -3px; }
  .choice input { min-height: 1.25rem; width: 1.25rem; height: 1.25rem; margin-top: 0.0625rem; flex: none; accent-color: var(--text); }
  .choice input:focus-visible { outline: 0; }
  .choice > span { min-width: 0; }
  .detail { display: block; white-space: pre-line; overflow-wrap: anywhere; }
  .line { white-space: pre-line; overflow-wrap: anywhere; font-weight: 400; }
  .buttons { margin-top: 0.25rem; }
  .buttons button { flex: 1 1 9rem; min-height: 3rem; border-radius: 1.5rem; }
  .buttons button.warn { background: rgba(232, 176, 75, 0.12); }
  /* This says why nothing happens yet, and takes no room. */
  .buttons button[aria-disabled='true'] { background: none; border: 1px dashed var(--control); }
  /* Nothing here moves. */
  .sheet, .sheet :global(*), .sheet :global(*::before), .sheet :global(*::after) { animation: none !important; transition: none !important; }
</style>
