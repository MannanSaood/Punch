<script lang="ts">
  import { copy } from '../shared/api.ts'
  import type { Session } from '../shared/types.ts'
  import { useDesk } from './desk.svelte.ts'
  import Icon from './Icon.svelte'

  let { session, code, cancel = 'Cancel' }: { session: Session; code: string; cancel?: string } = $props()
  const desk = useDesk()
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

<div class="buttons">
  <button class="main large" onclick={take}><Icon name={copied ? 'done' : 'copy'} />{copied ? 'Copied' : 'Copy'}</button>
  <button class="large" onclick={() => desk.stop(session)}>{cancel}</button>
</div>
