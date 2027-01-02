<script lang="ts">
  // The same files for several devices.
  import { dismiss } from '../../shared/api.ts'
  import { isOver, size } from '../../shared/format.ts'
  import type { Session } from '../../shared/types.ts'
  import Back from '../Back.svelte'
  import { useDesk } from '../desk.svelte.ts'
  import Icon from '../Icon.svelte'
  import People from '../People.svelte'
  import { files } from '../words.ts'

  let { all }: { all: Session[] } = $props()
  const desk = useDesk()
  const running = $derived(all.filter((it) => !isOver(it)))
  const sent = $derived(all.filter((it) => it.state.is === 'done').length)
  const total = $derived(all[0]!.files.reduce((sum, it) => sum + it.size, 0))
  const headline = $derived(running.length ? `Sending to ${all.length} devices` : sent === all.length ? `Sent to ${all.length} devices` : `Sent to ${sent} of ${all.length} devices`)
  $effect(() => {
    desk.say(headline)
    void desk.settle()
  })

  function close() {
    for (const it of all) void dismiss(it.id).catch(() => {})
    desk.go('home')
  }
</script>

<Back to="home" label="Home" title={headline} />
<p class="lead"><span class="name">{files(all[0]!.files)}</span>, {size(total)}</p>
<People {all} />
<div class="buttons">
  {#if running.length}<button class="large" onclick={() => running.forEach((it) => desk.stop(it))}><Icon name="stop" />Stop all</button>
  {:else}<button class="main large" onclick={close}>Done</button>{/if}
</div>
