<script lang="ts">
  // The only page that can approve anything. It shows what Rust wrote, as text,
  // and nothing else runs here.
  import { onMount } from 'svelte'
  import { problem, question } from '../shared/api.ts'
  import type { Sheet } from '../shared/types.ts'
  import './desktop.css'
  import './scale.ts'
  import { sentence } from './words.ts'

  let sheet = $state<Sheet>()
  let chosen = $state<boolean[]>([])
  let error = $state('')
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
            <label class="choice">
              <input type="checkbox" bind:checked={chosen[index]} />
              <span>
                <b class={['name', { warn: choice.careful }]}>{choice.text}</b>
                <span class="detail note">{choice.detail}</span>
              </span>
            </label>
          {/each}
        </div>
      {/if}
      {#each sheet.lines as line, index (index)}<p class="name line">{line}</p>{/each}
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
  h1 { font: 700 1.25rem/1.35 var(--mono); }
  .words { display: grid; gap: 0.5rem; padding-left: 2.5rem; font-size: 1.5rem; font-weight: 700; list-style: decimal; }
  .words li::marker { font-size: 0.9375rem; font-weight: 400; color: var(--text-2); }
  .choice { display: flex; gap: 0.75rem; align-items: start; padding: 0.625rem 0.25rem; border-bottom: 1px solid var(--line); }
  .choice:hover { background: var(--surface); }
  .choice:has(:focus-visible) { outline: 2px solid var(--text); outline-offset: -2px; }
  .choice input { min-height: 1.25rem; width: 1.25rem; height: 1.25rem; flex: none; accent-color: var(--text); }
  .choice input:focus-visible { outline: 0; }
  .choice > span { min-width: 0; }
  .detail { display: block; white-space: pre-line; overflow-wrap: anywhere; }
  .line { white-space: pre-line; }
  .buttons { margin-top: 0.5rem; }
  .buttons button { min-height: 2.75rem; min-width: 7rem; }
  /* The dashed look says why nothing happens yet, and takes no room. */
  .buttons button[aria-disabled='true'] { border-style: dashed; }
</style>
