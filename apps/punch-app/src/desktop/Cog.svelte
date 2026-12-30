<script lang="ts">
  // A round shape with waves, and something in it. Whoever drags it turns it,
  // and the button around it does nothing then.
  import { onMount, type Snippet } from 'svelte'
  import { waves } from '../shared/alive/body.ts'
  import { Gears } from '../shared/alive/gears.ts'

  type Props = {
    /** In rem, or in what a page takes for it. */
    size?: number
    look?: 'light' | 'dark'
    way?: 1 | -1
    /** How far it was moved. It rolls that far. */
    roll?: number
    children?: Snippet
  }
  let { size = 4.75, look = 'dark', way = 1, roll = 0, children }: Props = $props()
  // svelte-ignore state_referenced_locally
  const gears = new Gears([way], (turn) => [turn * way])

  let before: number | undefined
  $effect(() => {
    if (before !== undefined && roll !== before) gears.kick(roll > before ? 7 : -7)
    before = roll
  })
  onMount(() => {
    const area = gears.places[0]!.closest<HTMLElement>('button')
    const hold = (event: PointerEvent) => gears.hold(event, 0)
    const click = (event: Event) => gears.dragged && event.stopPropagation()
    area?.addEventListener('pointerdown', hold)
    area?.addEventListener('click', click, true)
    const stop = gears.start()
    return () => {
      stop()
      area?.removeEventListener('pointerdown', hold)
      area?.removeEventListener('click', click, true)
    }
  })
</script>

<span class={['cog', look]} style:--size={size} bind:this={gears.places[0]}>
  <svg viewBox="-100 -100 200 200" aria-hidden="true"><path bind:this={gears.lines[0]} d={waves(8, 100, 7)} /></svg>
  <span class="disc">{@render children?.()}</span>
</span>

<style>
  .cog { position: relative; flex: none; display: block; width: calc(var(--size) * var(--unit, 1rem)); height: calc(var(--size) * var(--unit, 1rem)); }
  svg { position: absolute; inset: 0; width: 100%; height: 100%; }
  .disc { position: absolute; inset: 7%; border-radius: 50%; display: grid; place-items: center; align-content: center; text-align: center; background: var(--raised); color: var(--text); }
  .dark path { fill: var(--raised); }
  .light path { fill: var(--text); }
  .light .disc { background: var(--text); color: var(--bg); }
  .disc > :global(.icon) { width: min(calc(var(--size) * var(--unit, 1rem) * 0.36), 20vw); height: min(calc(var(--size) * var(--unit, 1rem) * 0.36), 20vw); }
  @media (forced-colors: active) { path { fill: none !important; stroke: CanvasText; stroke-width: 2; } }
</style>
