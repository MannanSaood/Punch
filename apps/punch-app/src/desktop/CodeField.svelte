<script lang="ts">
  import { openCode, problem } from '../shared/api.ts'
  import { useDesk } from './desk.svelte.ts'
  import { sentence } from './words.ts'

  let { button = 'Receive', main = false }: { button?: string; main?: boolean } = $props()
  const desk = useDesk()
  let code = $state('')
  let wrong = $state('')
  let field = $state<HTMLInputElement>()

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

<form class="stack tight" onsubmit={open} novalidate>
  <div class="field">
    <label for="code">Code</label>
    <input
      class="input code" id="code" bind:this={field} bind:value={code} autocomplete="off" autocapitalize="off"
      spellcheck="false" maxlength="14" placeholder="0000-XXX-XXX" aria-describedby="code-note"
      aria-invalid={!!wrong} />
    <p class="note" id="code-note" role={wrong ? 'alert' : undefined}>
      {wrong || 'Four digits and six characters. Never 0, 1, I or O.'}
    </p>
  </div>
  <div class="buttons"><button class={{ main }}>{button}</button></div>
</form>
