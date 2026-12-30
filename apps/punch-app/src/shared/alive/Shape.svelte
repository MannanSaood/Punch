<script lang="ts">
  // A soft shape with something in it. It gives way where it is touched, and
  // turns into another one when `is` changes. Only decoration: whatever it
  // means has to be said in words next to it.
  import { onMount, type Snippet } from 'svelte'
  import { Body, type Form } from './body.ts'
  import { animate, awake, onwake, still } from './motion.ts'

  type Props = {
    is?: Form
    /** Goes from one to the next, for things that take a while. */
    turns?: Form[]
    /** Seconds until the next one. */
    each?: number
    /** In rem, or in `--unit`. */
    size?: number
    look?: 'full' | 'soft' | 'line'
    /** Breathes while somebody uses the app. */
    alive?: boolean
    children?: Snippet
  }
  let { is = 'circle', turns, each = 0.75, size = 2.75, look = 'full', alive = false, children }: Props = $props()

  let place: HTMLElement
  let line: SVGPathElement
  // svelte-ignore state_referenced_locally
  const body = new Body(turns?.[0] ?? is, still() ? 1 : 0.55)
  let shown = $state('')
  let since = 0
  let turn = 0
  let gone = false

  function frame(step: number, now: number) {
    if (turns && now - since > each) {
      since = now
      turn = (turn + 1) % turns.length
      body.become(turns[turn]!)
    }
    const breathes = alive && awake()
    const moves = body.step(step, breathes ? 1 : 0, now)
    line?.setAttribute('d', body.path(0, 0, 50))
    return (moves || !!turns) && !gone
  }
  function wake() {
    if (still()) {
      body.settle()
      shown = body.path(0, 0, 50)
    } else animate(frame)
  }

  $effect(() => {
    if (!turns) body.become(is)
    wake()
  })

  onMount(() => {
    // The whole button counts, and not only the shape in it.
    const area = place.closest<HTMLElement>('button, label, .touch') ?? place
    const touched = (event: PointerEvent) => {
      if (still()) return
      const box = place.getBoundingClientRect()
      const [x, y] = [event.clientX - box.x - box.width / 2, event.clientY - box.y - box.height / 2]
      body.push(Math.atan2(y, x), event.type === 'pointerdown' ? 7 : 2.5)
      animate(frame)
    }
    area.addEventListener('pointerdown', touched)
    area.addEventListener('pointerenter', touched)
    const stop = onwake(() => alive && wake())
    return () => {
      stop()
      area.removeEventListener('pointerdown', touched)
      area.removeEventListener('pointerenter', touched)
      gone = true
    }
  })
</script>

<span class={['shape', look]} style:--size={size} aria-hidden="true" bind:this={place}>
  <svg viewBox="-52 -52 104 104"><path bind:this={line} d={shown} /></svg>
  <span>{@render children?.()}</span>
</span>

<style>
  .shape { position: relative; display: inline-grid; place-items: center; flex: none; width: calc(var(--size) * var(--unit, 1rem)); height: calc(var(--size) * var(--unit, 1rem)); }
  svg { position: absolute; inset: 0; width: 100%; height: 100%; overflow: visible; }
  .shape > span { position: relative; display: grid; place-items: center; }
  .full { color: var(--bg); }
  .full path { fill: var(--text); }
  .soft path { fill: var(--raised-2); }
  .line { color: var(--text-2); }
  .line path { fill: none; stroke: var(--control); stroke-width: 3; }
  @media (forced-colors: active) { .full path { fill: CanvasText; } .full { color: Canvas; } }
</style>
