<script lang="ts">
  // Files on their way. The shape is what is still here: it goes out through the
  // top of the screen in drops, or comes in from there. Every drop is a part
  // that really arrived, so nothing drips when nothing moves.
  import { onMount } from 'svelte'
  import { Body } from './body.ts'
  import { animate, awake, onwake, Spring, still } from './motion.ts'

  type Props = {
    /** From 0 to 100. */
    value: number
    label: string
    way: 'out' | 'in'
    /** All of it is there. */
    over?: boolean
    /** Where it starts, from 0 to 100. */
    from?: number
    /** The camera in the screen, in pixels of the page. Drops go through it. */
    hole?: { x: number; y: number; size: number } | null
  }
  let { value, label, way, over = false, from = value, hole = null }: Props = $props()

  type Drop = { size: number; share: number; x: number; y: number; far: number; speed: number; free: boolean; wait: number }
  const TOP = -Math.PI / 2
  /** The smallest it gets while something is left. */
  const LEAST = 0.035

  let place: HTMLElement
  let sheet: SVGSVGElement
  let line: SVGPathElement
  let ties: SVGPathElement
  let ring = $state<SVGCircleElement>()
  const body = new Body('flower', still() ? 1 : 0.7)
  // svelte-ignore state_referenced_locally
  let given = from / 100
  let landed = given
  let drops: Drop[] = []
  let since = 1
  let gone = false
  let through = $state(false)
  const area = () => {
    const rest = way === 'out' ? 1 - given : landed
    return rest > 0.999 ? 1 : way === 'out' && given > 0.999 ? 0 : Math.max(rest, LEAST)
  }
  const wide = new Spring(Math.sqrt(area()), 120, 13)
  /** How much the edge of the screen, or the camera, bulges. */
  const wet = new Spring(0, 210, 12)

  const cut = (it: number) => it.toFixed(2)

  /** What holds two drops together, until it tears. */
  function neck(x1: number, y1: number, r1: number, x2: number, y2: number, r2: number, most: number) {
    const far = Math.hypot(x2 - x1, y2 - y1)
    if (r2 <= 0 || far > most || far <= Math.abs(r1 - r2)) return ''
    const meet = far < r1 + r2
    const own = meet ? Math.acos((r1 * r1 + far * far - r2 * r2) / (2 * r1 * far)) : 0
    const other = meet ? Math.acos((r2 * r2 + far * far - r1 * r1) / (2 * r2 * far)) : 0
    const to = Math.atan2(y2 - y1, x2 - x1)
    const side = Math.acos((r1 - r2) / far)
    const soft = 0.5 * Math.min(1, ((most - far) / (most - r1)) * 1.6)
    // Only as wide as the drop needs, and not half of the shape.
    const near = Math.max(own, Math.min(own + (side - own) * soft, Math.asin(Math.min((r2 * (1 + soft)) / r1, 1))))
    const away = Math.PI - other - (Math.PI - other - side) * soft
    const point = (x: number, y: number, r: number, at: number) => [x + Math.cos(at) * r, y + Math.sin(at) * r] as const
    const [a, b] = [point(x1, y1, r1, to + near), point(x1, y1, r1, to - near)]
    const [c, d] = [point(x2, y2, r2, to + away), point(x2, y2, r2, to - away)]
    const pull = Math.min(soft * 2.4, Math.hypot(a[0] - c[0], a[1] - c[1]) / (r1 + r2)) * Math.min(1, (far * 2) / (r1 + r2))
    // The large one would throw its corners too far.
    const [h1, h2] = [Math.min(r1, r2 * 2) * pull, r2 * pull]
    const turn = Math.PI / 2
    const [e, f] = [point(...a, h1, to + near - turn), point(...c, h2, to + away + turn)]
    const [g, h] = [point(...d, h2, to - away - turn), point(...b, h1, to - near + turn)]
    const all = [a, e, f, c, d, g, h, b].map((it) => `${cut(it[0])} ${cut(it[1])}`)
    return `M${all[0]}C${all[1]} ${all[2]} ${all[3]}L${all[4]}C${all[5]} ${all[6]} ${all[7]}Z`
  }
  const oval = (x: number, y: number, rx: number, ry: number) =>
    `M${cut(x - rx)} ${cut(y)}a${cut(rx)} ${cut(ry)} 0 1 1 ${cut(rx * 2)} 0a${cut(rx)} ${cut(ry)} 0 1 1 ${cut(-rx * 2)} 0Z`

  /** Where everything is now, in pixels of the drawing. */
  function measure() {
    const box = place.getBoundingClientRect()
    const all = sheet.getBoundingClientRect()
    const x = box.x - all.x + box.width / 2
    const y = box.y - all.y + box.height / 2
    const size = (box.width / 2) * wide.now
    // The drops leave from its highest point, wherever a push moved that.
    return { x, y, full: box.width / 2, size, top: size * body.far(TOP), goal: { x: hole?.x ?? x, y: hole?.y ?? 0 } }
  }
  type Place = ReturnType<typeof measure>

  /** Another part of it left, or is on its way here. */
  function next(at: Place, step: number) {
    since += step
    const due = value / 100 - given
    if (due <= 0 || since < (over || due > 0.3 ? 0.11 : 0.42)) return
    since = 0
    // What is left goes in a few drops, however fast it was.
    const share = Math.min(due, 0.17)
    given = value / 100 - given - share < 0.004 ? value / 100 : given + share
    const size = Math.min(Math.max(at.full * Math.sqrt(share) * 0.62, 5), 24)
    drops.push({ size, share, x: at.x, y: at.y - at.top + size * 0.4, far: 0, speed: way === 'out' ? 46 : 70, free: false, wait: way === 'out' ? 0 : 0.14 })
    if (way === 'out') body.push(TOP, -2 - size * 0.1)
    else wet.to = 1
  }

  /** Moves one drop. Returns whether it is still on its way. */
  function move(it: Drop, at: Place, step: number) {
    if ((it.wait -= step) > 0) return true
    it.speed += (way === 'in' ? 1500 : it.free ? 1900 : 210) * step
    it.far += it.speed * step
    if (way === 'out' && !it.free && it.far > it.size * 2.7) {
      it.free = true
      body.push(TOP, 2 + it.size * 0.12)
    }
    if (way === 'in' && it.far > it.size) wet.to = 0
    const long = way === 'out' ? it.y - at.goal.y + (hole ? 0 : it.size) : at.y - at.top - at.goal.y - it.size * 0.4
    if (it.far < long) return true
    if (way === 'out') wet.speed += 7
    else {
      landed = Math.min(landed + it.share, 1)
      body.push(TOP, 2.5 + it.size * 0.2)
    }
    return false
  }

  function draw(at: Place) {
    let all = at.size > 0.5 ? body.path(at.x, at.y, at.size) : ''
    let tied = ''
    for (const it of drops) {
      if (it.wait > 0) continue
      const y = way === 'out' ? it.y - it.far : at.goal.y - (hole ? 0 : it.size) + it.far
      const start = way === 'out' ? it.y : at.goal.y
      const long = Math.max(Math.abs(way === 'out' ? start - at.goal.y : at.y - at.top - start), 1)
      const part = Math.min(it.far / long, 1)
      const x = it.x + (at.goal.x - it.x) * (way === 'out' ? part * part : (1 - part) ** 2)
      // It gets narrow enough for the camera.
      let size = it.size
      if (hole) size = Math.min(size, hole.size * 0.4 + Math.abs(y - hole.y) * 0.32)
      const pull = 1 + Math.min(it.speed / 3200, 0.34)
      all += oval(x, y, size / pull, size * pull)
      if (at.size > 0.5) tied += neck(at.x, at.y, at.top * 0.88, x, y, size / pull, at.top + size * (way === 'out' ? 3.4 : 1.7))
    }
    const bulge = Math.max(wet.now, 0)
    if (!hole && bulge > 0.02) {
      const [half, deep] = [30 + 12 * bulge, 13 * bulge]
      tied += `M${cut(at.goal.x - half)} 0C${cut(at.goal.x - half * 0.45)} 0 ${cut(at.goal.x - half * 0.4)} ${cut(deep)} ${cut(at.goal.x)} ${cut(deep)}S${cut(at.goal.x + half * 0.45)} 0 ${cut(at.goal.x + half)} 0Z`
    }
    line.setAttribute('d', all)
    ties.setAttribute('d', tied)
    ring?.setAttribute('r', cut((hole?.size ?? 0) / 2 + 2 + bulge * 4))
    ring?.setAttribute('stroke-width', cut(Math.min(bulge * 4, 5)))
  }

  function frame(step: number, now: number) {
    if (gone || !line) return false
    next(measure(), step)
    const at = measure()
    drops = drops.filter((it) => move(it, at, step))
    wide.to = Math.sqrt(area())
    const breathes = !over || awake()
    const moves = [wide.step(step), wet.step(step), body.step(step, breathes ? 1 : 0, now)].some(Boolean)
    draw(measure())
    if (over && !drops.length && given > 0.999) through = true
    return moves || !!drops.length || !over
  }
  function wake() {
    if (!still()) return void animate(frame)
    given = landed = value / 100
    through = over
    wide.jump(Math.sqrt(area()))
    body.settle()
    draw(measure())
  }

  $effect(() => {
    void [value, over, hole]
    wake()
  })
  onMount(() => {
    const stop = onwake(wake)
    // Without movement nothing else would notice that its place changed.
    const sizes = new ResizeObserver(() => still() && draw(measure()))
    sizes.observe(place)
    sizes.observe(sheet)
    return () => {
      gone = true
      stop()
      sizes.disconnect()
    }
  })
</script>

<div class={['drops', way]} role="progressbar" aria-label={label} aria-valuenow={value} aria-valuemin={0} aria-valuemax={100}>
  <div class="place" bind:this={place}>
    <svg class="all" viewBox="-100 -100 200 200" aria-hidden="true"><path d={new Body('flower').path(0, 0, 100)} /></svg>
    {#if through}<svg class="yes" viewBox="0 0 24 24" aria-hidden="true"><path d="M5 12.5l4.6 4.6L19 7.5" pathLength="1" /></svg>{/if}
  </div>
  <svg class="sheet-of-drops" aria-hidden="true" bind:this={sheet}>
    <path bind:this={line} /><path bind:this={ties} />
    {#if hole}<circle bind:this={ring} cx={hole.x} cy={hole.y} r="0" />{/if}
  </svg>
</div>

<style>
  /* Nothing around it may move, or its drawing would move with it. */
  .drops { display: grid; place-items: center; animation: none !important; }
  .place { position: relative; width: var(--wide, 15rem); aspect-ratio: 1; display: grid; place-items: center; color: var(--text); }
  /* The last drop is through. */
  .yes { position: relative; z-index: 4; width: 36%; }
  .yes path { fill: none; stroke: currentColor; stroke-width: 2.2; stroke-linecap: round; stroke-linejoin: round; stroke-dasharray: 1; animation: write 0.4s ease-out backwards; }
  @keyframes write { from { stroke-dashoffset: 1; } }
  .in > .place { color: var(--bg); }
  .all { position: absolute; inset: 0; width: 100%; height: 100%; overflow: visible; }
  .all path { fill: var(--card); }
  /* It lies over the whole screen, and nothing can be tapped on it. */
  .sheet-of-drops { position: fixed; inset: 0; z-index: 3; width: 100%; height: 100%; pointer-events: none; }
  .sheet-of-drops path { fill: var(--text); }
  circle { fill: none; stroke: var(--text); }
  @media (prefers-reduced-motion: reduce) { .yes path { animation: none; } }
  @media (forced-colors: active) {
    .sheet-of-drops path { fill: CanvasText; }
    .all path { fill: none; stroke: CanvasText; stroke-width: 2; }
    .place { color: CanvasText; }
    .in > .place { color: Canvas; }
  }
</style>
