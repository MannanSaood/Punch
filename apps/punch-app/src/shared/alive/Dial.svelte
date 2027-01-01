<script lang="ts">
  // A ring of dots that somebody can turn, open at the bottom. They become
  // larger towards the loud end. It does not show how loud it is, because
  // nobody tells it.
  import { onMount } from 'svelte'
  import { animate, Spring, still } from './motion.ts'

  let { off = false, turned }: { off?: boolean; turned: (more: boolean) => void } = $props()

  const DOTS = 41
  /** Degrees from the top to each end. */
  const END = 138
  /** So many degrees are one step. */
  const STEP = 9
  const FAR = 45.5
  const REACH = 26
  const at = (index: number) => -END + (index / (DOTS - 1)) * 2 * END
  const size = (index: number) => 0.5 + (index / (DOTS - 1)) * 1.15
  const all = Array.from({ length: DOTS }, (_, index) => {
    const angle = (at(index) * Math.PI) / 180
    return { x: 50 + FAR * Math.sin(angle), y: 50 - FAR * Math.cos(angle) }
  })

  let place: HTMLElement
  const dots: SVGCircleElement[] = []
  const glow = new Spring(0, 260, 20)
  let finger = 0
  let wave: { age: number; more: boolean } | undefined

  function draw() {
    dots.forEach((dot, index) => {
      const held = Math.max(0, 1 - Math.abs(at(index) - finger) / REACH) * Math.max(0, glow.now)
      const from = wave && (wave.more ? wave.age : 1 - wave.age) * 2.4 * END - 1.2 * END
      const passes = from === undefined ? 0 : Math.max(0, 1 - Math.abs(at(index) - from) / 34) * 0.7
      const most = Math.max(held, passes)
      dot.setAttribute('r', (size(index) + 1.5 * most ** 1.5).toFixed(2))
      dot.style.opacity = (0.45 + 0.55 * most).toFixed(2)
    })
  }
  let gone = false
  function frame(step: number) {
    if (gone) return false
    const moves = glow.step(step)
    if (wave && (wave.age += step / 0.6) >= 1) wave = undefined
    draw()
    return moves || !!wave
  }
  function wake() {
    if (!still()) return void animate(frame)
    glow.jump()
    draw()
  }
  /** Light goes along the ring, because a button was pressed. */
  export function run(more: boolean) {
    if (still()) return
    wave = { age: 0, more }
    wake()
  }

  /** From -180 to 180, and 0 is at the top. */
  function angle(event: PointerEvent) {
    const box = place.getBoundingClientRect()
    const [x, y] = [event.clientX - box.x - box.width / 2, event.clientY - box.y - box.height / 2]
    return { angle: (Math.atan2(x, -y) * 180) / Math.PI, far: Math.hypot(x, y) / (box.width / 2) }
  }
  let holds: number | undefined
  let last = 0
  let sum = 0
  function down(event: PointerEvent) {
    const it = angle(event)
    if (off || holds !== undefined || it.far < 0.72 || Math.abs(it.angle) > END + 8) return
    holds = event.pointerId
    place.setPointerCapture(event.pointerId)
    finger = last = it.angle
    sum = 0
    glow.to = 1
    wake()
  }
  function move(event: PointerEvent) {
    if (event.pointerId !== holds) return
    const now = angle(event).angle
    // Across the bottom it goes on from the other side.
    sum += ((now - last + 540) % 360) - 180
    last = finger = now
    for (; Math.abs(sum) >= STEP; sum -= Math.sign(sum) * STEP) turned(sum > 0)
    wake()
  }
  function up(event: PointerEvent) {
    if (event.pointerId !== holds) return
    holds = undefined
    glow.to = 0
    wake()
  }
  onMount(() => {
    draw()
    return () => void (gone = true)
  })
</script>

<!-- The buttons next to it do the same. -->
<div class={{ off }} aria-hidden="true" bind:this={place} onpointerdown={down} onpointermove={move} onpointerup={up} onpointercancel={up}>
  <svg viewBox="0 0 100 100">{#each all as dot, index (index)}<circle bind:this={dots[index]} cx={dot.x} cy={dot.y} />{/each}</svg>
</div>

<style>
  div { position: absolute; inset: 0; touch-action: none; }
  svg { width: 100%; height: 100%; overflow: visible; }
  circle { fill: var(--text); }
  .off { opacity: .4; }
</style>
