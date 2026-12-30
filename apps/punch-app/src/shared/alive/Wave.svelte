<script lang="ts">
  // How much is done. The part behind it swings while something moves, and lies
  // flat when nothing does.
  import { onMount } from 'svelte'
  import { animate, Spring, still } from './motion.ts'

  type Props = {
    /** From 0 to 100. */
    value: number
    label: string
    moves?: boolean
  }
  let { value, label, moves = true }: Props = $props()

  const HEIGHT = 16
  let place: HTMLElement
  let width = $state(0)
  let done: SVGPathElement
  let rest: SVGPathElement
  const at = new Spring(0, 60, 14)
  const high = new Spring(0, 90, 13)
  let shift = 0
  let gone = false

  function draw() {
    if (!done || !width) return
    const middle = HEIGHT / 2
    const end = 3 + (width - 6) * Math.min(Math.max(at.now / 100, 0), 1)
    let line = ''
    for (let x = 3; x < end; x += 3) {
      // Flat at both ends, so that it is clear where it ends.
      const calm = Math.min((x - 3) / 16, (end - x) / 16, 1)
      line += `${line ? 'L' : 'M'}${x} ${(middle + Math.sin((x - shift) / 6.2) * 3.4 * high.now * calm).toFixed(2)}`
    }
    done.setAttribute('d', `${line || `M3 ${middle}`}L${end.toFixed(2)} ${middle}`)
    const from = end + 10
    rest.setAttribute('d', from < width - 3 ? `M${from.toFixed(2)} ${middle}H${width - 3}` : '')
  }
  function frame(step: number) {
    shift += step * 26
    const [one, two] = [at.step(step), high.step(step)]
    draw()
    return (one || two || high.to > 0) && !gone
  }

  $effect(() => {
    at.to = value
    high.to = moves && value > 0 && value < 100 ? 1 : 0
    void width
    if (still()) {
      at.jump()
      high.jump(0)
      draw()
    } else animate(frame)
  })
  onMount(() => {
    const sizes = new ResizeObserver(() => (width = Math.round(place.clientWidth)))
    sizes.observe(place)
    return () => {
      gone = true
      sizes.disconnect()
    }
  })
</script>

<div class="wave" role="progressbar" aria-label={label} aria-valuenow={value} aria-valuemin={0} aria-valuemax={100} bind:this={place}>
  <svg {width} height={HEIGHT} aria-hidden="true"><path class="rest" bind:this={rest} /><path bind:this={done} /></svg>
</div>

<style>
  .wave { height: 16px; min-width: 0; overflow: hidden; }
  svg { display: block; }
  path { fill: none; stroke: var(--text); stroke-width: 5; stroke-linecap: round; stroke-linejoin: round; }
  .rest { stroke: var(--raised-2); }
  @media (forced-colors: active) { path { stroke: Highlight; } .rest { stroke: GrayText; } }
</style>
