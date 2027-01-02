<script lang="ts">
  // The same files for several devices. Each one fills up with what it got, and
  // a click shows more about it.
  import { dismiss } from '../../shared/api.ts'
  import { formOf } from '../../shared/alive/body.ts'
  import Fill from '../../shared/alive/Fill.svelte'
  import { isOver, level, size, visible } from '../../shared/format.ts'
  import type { Session } from '../../shared/types.ts'
  import Back from '../Back.svelte'
  import { useDesk } from '../desk.svelte.ts'
  import Icon from '../Icon.svelte'
  import { files, isPhone, shortly } from '../words.ts'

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
<div class="tiles fill">
  {#each all as it (it.id)}
    <button class="tile" onclick={() => desk.go('session', it.id)}>
      <Fill is={formOf(it.peer?.name ?? '')} value={level(it)} size={9} off={isOver(it) && it.state.is !== 'done'}>
        <Icon name={it.state.is === 'done' ? 'done' : isPhone(desk.device(it.peer?.id ?? '')?.platform ?? '') ? 'phone' : 'computer'} />
      </Fill>
      <span class="name">{visible(it.peer?.name ?? '')}</span>
      <span class="note">{shortly(it)}</span>
    </button>
  {/each}
</div>
<div class="buttons">
  {#if running.length}<button class="large" onclick={() => running.forEach((it) => desk.stop(it))}><Icon name="stop" />Stop all</button>
  {:else}<button class="main large" onclick={close}>Done</button>{/if}
</div>

<style>
  .tile :global(.fill) { margin-bottom: 0.625rem; transition: transform 0.6s var(--spring); }
  .tile:hover :global(.fill) { transform: scale(1.05); }
</style>
