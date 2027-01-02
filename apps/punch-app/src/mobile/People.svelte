<script lang="ts">
  // Everybody in a group. Each one fills up with what came or went, and a tap
  // shows more about it.
  import { formOf } from '../shared/alive/body.ts'
  import Fill from '../shared/alive/Fill.svelte'
  import { isOver, level, visible } from '../shared/format.ts'
  import type { Session } from '../shared/types.ts'
  import { punch, stopping, words } from './app.svelte.ts'
  import Icon from './Icon.svelte'
  import { nav } from './nav.svelte.ts'
  import { say } from './text.ts'

  let { all }: { all: Session[] } = $props()
  const isPhone = (it: Session) => ['android', 'ios'].includes(punch.devices.find((one) => one.id === it.peer?.id)?.platform ?? '')

  function status(it: Session) {
    const { state } = it
    const comes = it.kind === 'receive'
    if (stopping.has(it.id) && !isOver(it)) return say.stopping
    if (state.is === 'running') return `${level(it)}%`
    if (state.is === 'failed') return words(state.error)[0]
    if (state.is === 'joining') return it.guest ? say.group.next : say.group.joining
    if (state.is === 'question') return say.group.question
    if (state.is === 'done' && comes) return say.group.received
    return say.several.is[state.is] ?? say.wait.trying
  }
</script>

<div class="grid">
  {#each all as it (it.id)}
    <button onclick={() => nav.go({ at: 'session', id: it.id })}>
      <Fill is={formOf(it.peer?.name ?? it.guest ?? '')} value={level(it)} size={7} off={isOver(it) && it.state.is !== 'done'}>
        <Icon name={it.state.is === 'done' ? 'ok' : !it.peer ? 'person' : isPhone(it) ? 'phone' : 'devices'} size={30} />
      </Fill>
      <span class="name">{visible(it.peer?.name ?? it.guest ?? say.group.someone)}</span>
      <span class="n t2">{status(it)}</span>
    </button>
  {/each}
</div>

<style>
  .grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(140px, 100%), 1fr)); gap: 28px 12px; padding-top: 8px; }
  :global(main) .grid button { display: grid; justify-items: center; align-content: start; gap: 4px; min-width: 0; text-align: center; }
  .grid :global(.fill) { margin-bottom: 8px; }
  .grid span { max-width: 100%; overflow-wrap: anywhere; }
  :global(.big) .grid { grid-template-columns: 1fr; }
</style>
