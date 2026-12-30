<script lang="ts">
  import type { Snippet } from 'svelte'
  import { copy } from '../shared/api.ts'
  import type { Session } from '../shared/types.ts'
  import { useDesk } from './desk.svelte.ts'
  import Icon from './Icon.svelte'

  let { session, code, children }: { session: Session; code: string; children: Snippet } = $props()
  const desk = useDesk()
  // Letter by letter, or a screen reader makes words of it.
  const spelled = $derived([...code].join(' '))
  let copied = $state(false)
  let timer: ReturnType<typeof setTimeout> | undefined
  const take = () =>
    desk.run(async () => {
      await copy(code)
      copied = true
      desk.say('Code copied.')
      clearTimeout(timer)
      timer = setTimeout(() => (copied = false), 2500)
    })
</script>

<div class="code-box">
  <p class="big-code"><span aria-hidden="true">{#each code as letter, index}<i style:--n={index}>{letter}</i>{/each}</span><span class="sr">Code {spelled}</span></p>
  <p class="lead">{@render children()}</p>
  <div class="buttons">
    <button class="main" onclick={take}><Icon name={copied ? 'done' : 'copy'} />{copied ? 'Copied' : 'Copy'}</button>
    <button onclick={() => desk.stop(session)}>Cancel</button>
  </div>
</div>
