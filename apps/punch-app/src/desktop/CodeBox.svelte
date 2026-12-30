<script lang="ts">
  import type { Snippet } from 'svelte'
  import { copy } from '../shared/api.ts'
  import type { Session } from '../shared/types.ts'
  import { useDesk } from './desk.svelte.ts'

  let { session, code, children }: { session: Session; code: string; children: Snippet } = $props()
  const desk = useDesk()
  // Letter by letter, or a screen reader makes words of it.
  const spelled = $derived([...code].join(' '))
</script>

<div class="code-box solid">
  <p>{@render children()}</p>
  <p class="big-code"><span aria-hidden="true">{code}</span><span class="sr">Code {spelled}</span></p>
  <p class="note">Works once. It stops working when you cancel.</p>
  <div class="buttons">
    <button class="main" onclick={() => desk.run(async () => { await copy(code); desk.tell('Code copied.') })}>Copy</button>
    <button onclick={() => desk.stop(session)}>Cancel</button>
  </div>
</div>
