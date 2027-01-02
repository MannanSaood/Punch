<script lang="ts">
  // Everybody in a group. Each one fills up with what came or went, and a click
  // shows more about it.
  import { formOf } from '../shared/alive/body.ts'
  import Fill from '../shared/alive/Fill.svelte'
  import { isOver, level, visible } from '../shared/format.ts'
  import type { Session } from '../shared/types.ts'
  import { useDesk } from './desk.svelte.ts'
  import Icon from './Icon.svelte'
  import { isPhone, shortly } from './words.ts'

  let { all, size = 9 }: { all: Session[]; size?: number } = $props()
  const desk = useDesk()
</script>

<div class="tiles fill" style:--least="{size + 3}rem">
  {#each all as it (it.id)}
    <button class="tile" onclick={() => desk.go('session', it.id)}>
      <Fill is={formOf(it.peer?.name ?? it.guest ?? '')} value={level(it)} {size} off={isOver(it) && it.state.is !== 'done'}>
        <Icon name={it.state.is === 'done' ? 'done' : !it.peer ? 'person' : isPhone(desk.device(it.peer?.id ?? '')?.platform ?? '') ? 'phone' : 'computer'} />
      </Fill>
      <span class="name">{visible(it.peer?.name ?? it.guest ?? 'Someone')}</span>
      <span class="note">{shortly(it)}</span>
    </button>
  {/each}
</div>

<style>
  .tile :global(.fill) { margin-bottom: 0.625rem; transition: transform 0.6s var(--spring); }
  .tile:hover :global(.fill) { transform: scale(1.05); }
</style>
