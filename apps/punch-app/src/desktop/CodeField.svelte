<script lang="ts">
  import type { Snippet } from 'svelte'
  import { openCode, problem } from '../shared/api.ts'
  import { useDesk } from './desk.svelte.ts'
  import Icon from './Icon.svelte'
  import { sentence } from './words.ts'

  /** `letters` is how many characters are there, for whatever moves with them. */
  let { button = 'Receive', letters = $bindable(0), children }: { button?: string; letters?: number; children?: Snippet } = $props()
  const desk = useDesk()
  let code = $state('')
  let wrong = $state('')
  let field = $state<HTMLInputElement>()
  $effect(() => {
    letters = Math.min(code.replace(/[^a-z0-9]/gi, '').length, 10)
  })

  async function open(event: SubmitEvent) {
    event.preventDefault()
    wrong = ''
    try {
      desk.go('session', await openCode(code))
    } catch (error) {
      const it = problem(error)
      if (it.code !== 'invalid_code') return desk.fail(it)
      wrong = sentence(it.message)
      field?.focus()
    }
  }
</script>

<form class={['enter', { wrong, full: letters === 10 }]} onsubmit={open} novalidate>
  <div class="line">
    <input
      class="code" id="code" bind:this={field} bind:value={code} autocomplete="off" autocapitalize="off"
      spellcheck="false" maxlength="14" placeholder="0000-XXX-XXX" aria-label="Code" aria-describedby="code-note"
      aria-invalid={!!wrong} />
    <button aria-label={button} title={button}><Icon name="next" /></button>
  </div>
  <p id="code-note" class={{ sr: !wrong }} role={wrong ? 'alert' : undefined}>{wrong || 'The code from the other device'}</p>
  <!-- What went wrong takes its place. -->
  {#if !wrong}{@render children?.()}{/if}
</form>

<style>
  .enter { display: grid; grid-template-columns: minmax(0, 1fr); gap: 0.6em; justify-items: center; width: 100%; }
  .line { display: flex; gap: 0.25em; width: 14.5em; max-width: 100%; padding: 0.3em; border-radius: 2em; background: var(--bg); transition: scale 0.5s var(--spring); }
  .line:focus-within { scale: 1.04; }
  .code { flex: 1; min-width: 0; width: 0; min-height: 2.75em; padding: 0.1em 0 0 0.9em; border-color: transparent; border-radius: 1.5em; background: none; font: 700 1.2em/1.2 var(--mono); text-transform: uppercase; }
  .code::placeholder { color: var(--text-3); opacity: 1; }
  .code:focus-visible { outline-offset: -3px; }
  .line button { flex: none; width: 3.3em; min-height: 3.3em; padding: 0; border-radius: 50%; font-size: 1em; }
  /* The code is complete. */
  .full .line button { background: var(--text); color: var(--bg); }
  .full .line button:focus-visible { outline-color: var(--bg); outline-offset: -4px; }
  p { max-width: 16em; font-size: max(0.8125rem, 0.85em); color: var(--text-2); }
  .enter > :global(.link) { min-height: 2.25rem; color: var(--text-2); font-size: max(0.8125rem, 0.85em); text-align: center; }
  .wrong p { color: var(--text); font-weight: 600; }
  .wrong .line { animation: shake 0.45s var(--glide); }
</style>
