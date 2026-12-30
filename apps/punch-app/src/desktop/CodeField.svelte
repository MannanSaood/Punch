<script lang="ts">
  import { openCode, problem } from '../shared/api.ts'
  import { useDesk } from './desk.svelte.ts'
  import { sentence } from './words.ts'

  /** `letters` is how many characters are there, for the wall next to it. */
  let { button = 'Receive', main = false, letters = $bindable(0) }: { button?: string; main?: boolean; letters?: number } = $props()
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

<form class={['stack tight', { wrong }]} onsubmit={open} novalidate>
  <div class="field">
    <label class="label" for="code">Code</label>
    <input
      class="input code" id="code" bind:this={field} bind:value={code} autocomplete="off" autocapitalize="off"
      spellcheck="false" maxlength="14" placeholder="0000-XXX-XXX" aria-describedby="code-note"
      aria-invalid={!!wrong} />
    <p class="note" id="code-note" role={wrong ? 'alert' : undefined}>
      {wrong || 'From the other device. Capital letters do not matter.'}
    </p>
  </div>
  <div class="buttons"><button class={{ main }}>{button}</button></div>
</form>
