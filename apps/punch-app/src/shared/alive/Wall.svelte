<script lang="ts" module>
  export type How =
    /** Nobody is on the other side yet. */
    | 'alone'
    /** Looking for the other side. */
    | 'look'
    /** This side knocks, and somebody there has to answer. */
    | 'ask'
    /** The other side knocks, and this side has to answer. */
    | 'offer'
    /** They know about each other, and nothing happens yet. */
    | 'both'
    /** Both sides knock at the same time. */
    | 'knock'
    | 'direct'
    | 'relay'
    /** It worked. */
    | 'done'
    /** It ended, and nobody is there any more. */
    | 'over'
    /** Paired: they belong together. */
    | 'pair'
</script>

<script lang="ts">
  // The logo as a live drawing: two devices, and the wall between them. It shows
  // what `how` says, and nothing here is said only by a picture.
  import { onMount } from 'svelte'
  import { Body, type Form } from './body.ts'
  import { feel } from './feel.ts'
  import { animate, awake, onwake, Spring, still } from './motion.ts'

  type Props = {
    how?: How
    mine?: Form
    theirs?: Form
    /** Something travels: away from here, to here, or both. */
    flow?: 'out' | 'in' | 'both'
    /** How far the wall is open, from 0 to 1, if `how` does not say it. */
    open?: number
    /** Counts pushes from this side. */
    push?: number
    /** Only the wall and the two next to it, high instead of wide. */
    tall?: boolean
  }
  let { how = 'alone', mine = 'circle', theirs = 'circle', flow, open = 0, push = 0, tall = false }: Props = $props()

  // svelte-ignore state_referenced_locally
  const [W, H, R] = tall ? [150, 320, 21] : [340, 130, 27]
  const [X, Y] = [W / 2, H / 2]
  const THICK = 11
  /** Where a body stands: far away, close, and at the wall. */
  // svelte-ignore state_referenced_locally
  const [far, near, wall] = tall ? [50, 44, 27] : [104, 62, 33]

  let svg: SVGSVGElement
  // svelte-ignore state_referenced_locally
  const [left, right] = [new Body(mine), new Body(theirs)]
  const [leftX, rightX] = [new Spring(far, 120, 13), new Spring(far, 120, 13)]
  const [leftY, rightY] = [new Spring(0, 90, 12), new Spring(0, 90, 12)]
  const gap = new Spring(0, 150, 11)
  /** The wall gives way to one side. */
  const bend = new Spring(0, 260, 9)
  const link = new Spring(0, 90, 16)
  const over = new Spring(0, 90, 16)
  /** How much of the other device is there. */
  const there = new Spring(0, 120, 15)
  const fade = new Spring(1, 90, 16)

  // How long this state is on, and which knock it is.
  let time = 0
  let beat = -1
  // Not in the page as such: they are drawn like the rest.
  const dots = [0, 0.25, 0.5, 0.75]

  function aim() {
    const met = how === 'direct' || how === 'done' || how === 'pair'
    const joined = how === 'pair'
    leftX.to = rightX.to = joined ? R * 0.92 : met ? near : far
    leftY.to = rightY.to = 0
    gap.to = joined ? 1.5 : met ? 1 : how === 'relay' ? 0 : open
    link.to = met && !joined ? 1 : 0
    over.to = how === 'relay' ? 1 : 0
    there.to = met || ['relay', 'knock', 'both', 'offer', 'ask'].includes(how) ? 1 : 0
    fade.to = joined ? 0.35 : 1
    left.become(how === 'done' ? 'sun' : mine)
    right.become(how === 'done' ? 'sun' : theirs)
  }

  /** One push against the wall. It opens a little if both sides do it. */
  function hit(ours: boolean, other: boolean, force = 1) {
    if (ours) left.push(0, 6 * force)
    if (other) right.push(Math.PI, 6 * force)
    if (ours && other) {
      gap.speed += 5.5 * force
      feel('animations', 'tick')
    } else bend.speed += (ours ? 130 : -130) * force
    for (const it of [ours && leftX, other && rightX]) if (it) it.speed = Math.abs(it.speed) * 0.7
  }

  function frame(step: number, now: number) {
    time += step
    const rhythm = how === 'knock' ? 1.15 : how === 'ask' || how === 'offer' ? 2 : 0
    if (rhythm) {
      const count = Math.floor(time / rhythm)
      const part = (time % rhythm) / rhythm
      const goes = part < 0.32
      const [ours, other] = [how !== 'offer', how !== 'ask']
      if (ours) leftX.to = goes ? wall - 6 : far
      if (other) rightX.to = goes ? wall - 6 : far
      if (goes && (ours ? leftX : rightX).now < wall + 2 && beat !== count) {
        beat = count
        hit(ours, other)
      }
    } else if (how === 'look') leftY.to = Math.sin(time * 1.7) * H * 0.2
    if (pushed) {
      leftX.to = wall - 6
      if (leftX.now < wall + 2) {
        pushed = false
        hit(true, false, 1.3)
        aim()
      }
    }

    const busy = !!rhythm || how === 'look' || pushed
    const life = busy || flow || awake() ? 1 : 0
    let moves = busy || !!flow
    for (const it of [leftX, rightX, leftY, rightY, gap, bend, link, over, there, fade]) moves = it.step(step) || moves
    moves = left.step(step, life, now) || moves
    moves = right.step(step, life, now + 9) || moves
    if (flow)
      dots.forEach((it, index) => {
        dots[index] = it + step * 0.55
        if (dots[index]! < 1) return
        dots[index]! -= 1
        if (flow !== 'in') right.push(Math.PI, 1.6)
        if (flow !== 'out') left.push(0, 1.6)
      })
    draw()
    return moves && !gone
  }

  const set = (it: Element, all: Record<string, string | number>) => {
    for (const [name, value] of Object.entries(all)) it.setAttribute(name, String(value))
  }
  const cut = (it: number) => it.toFixed(2)

  function draw() {
    if (!svg) return
    const all = [...svg.children]
    const [upper, lower, line, arc] = all
    const [one, two, empty] = all.slice(-3)
    const points = all.slice(4, -3)
    const [ax, bx] = [X - leftX.now, X + rightX.now]
    const [ay, by] = [Y + leftY.now, Y + rightY.now]
    const hole = Math.max(gap.now, 0) * (tall ? 46 : 27)
    // The wall gives way most in the middle.
    const bent = (y: number) => X + bend.now * Math.exp(-(((y - Y) / (H * 0.2)) ** 2))
    const side = (from: number, to: number) => {
      let path = ''
      for (let index = 0; index <= 10; index += 1) {
        const y = from + ((to - from) * index) / 10
        path += `${index ? 'L' : 'M'}${cut(bent(y))} ${cut(y)}`
      }
      return path
    }
    const top = THICK / 2 + 1 + over.now * H * 0.24
    const end = Math.min(hole + (hole > 1 ? THICK / 2 : 0), Y - top - 1)
    set(upper!, { d: side(top, Y - end), opacity: cut(fade.now) })
    set(lower!, { d: side(Y + end, H - THICK / 2 - 1), opacity: cut(fade.now) })
    // The line grows from both sides and meets in the wall.
    const reach = Math.min(Math.max(link.now, 0), 1)
    set(line!, {
      d: `M${cut(ax)} ${cut(ay)}L${cut(ax + (X - ax) * reach)} ${cut(ay + (Y - ay) * reach)}M${cut(bx)} ${cut(by)}L${cut(bx + (X - bx) * reach)} ${cut(by + (Y - by) * reach)}`,
      opacity: reach > 0.01 ? 1 : 0,
    })
    const high = 9 - Y
    const around = (it: number) => {
      const wide = (bx - ax) * 0.3
      const [p, q] = [1 - it, it]
      return [
        p ** 3 * ax + 3 * p * p * q * (ax + wide) + 3 * p * q * q * (bx - wide) + q ** 3 * bx,
        p ** 3 * ay + 3 * p * p * q * (Y + high * 1.33) + 3 * p * q * q * (Y + high * 1.33) + q ** 3 * by,
      ] as const
    }
    const wide = (bx - ax) * 0.3
    set(arc!, {
      d: `M${cut(ax)} ${cut(ay)}C${cut(ax + wide)} ${cut(Y + high * 1.33)} ${cut(bx - wide)} ${cut(Y + high * 1.33)} ${cut(bx)} ${cut(by)}`,
      opacity: cut(Math.min(Math.max(over.now, 0), 1)),
      'stroke-dashoffset': cut(100 * (1 - Math.min(Math.max(over.now, 0), 1))),
    })
    set(one!, { d: left.path(ax, ay, R) })
    const size = Math.max(there.now, 0)
    set(two!, { d: size > 0.02 ? right.path(bx, by, R * size) : '' })
    set(empty!, { cx: bx, cy: by, r: R * 0.86, opacity: cut(Math.min(Math.max(1 - there.now, 0), 1)) })
    points.forEach((it, index) => {
      const at = flow === 'in' || (flow === 'both' && index % 2) ? 1 - dots[index]! : dots[index]!
      const [x, y] = how === 'relay' ? around(at) : [ax + (bx - ax) * at, ay + (by - ay) * at]
      const seen = flow && (how === 'direct' || how === 'relay') ? 1 : 0
      set(it, { cx: cut(x), cy: cut(y), opacity: seen })
    })
  }

  let gone = false
  let pushed = false
  let pushes = 0
  let was: How | undefined
  function wake() {
    if (still()) {
      for (const it of [leftX, rightX, leftY, rightY, gap, bend, link, over, there, fade]) it.jump()
      left.settle()
      right.settle()
      draw()
    } else animate(frame)
  }

  $effect(() => {
    // Everything that this draws.
    void [how, mine, theirs, flow, open]
    if (was !== how) {
      time = 0
      beat = -1
      // It breaks through: both throw themselves at it once more.
      if (how === 'direct' && was !== undefined) {
        gap.speed += 9
        feel('animations', 'hold')
      }
      was = how
    }
    aim()
    wake()
  })
  $effect(() => {
    if (push > pushes && !still()) {
      pushed = true
      wake()
    }
    pushes = push
  })
  onMount(() => {
    const stop = onwake(wake)
    return () => {
      gone = true
      stop()
    }
  })

  /** A touch goes through whatever is there. */
  function touch(event: PointerEvent) {
    if (still()) return
    const box = svg.getBoundingClientRect()
    const [x, y] = [((event.clientX - box.x) / box.width) * W, ((event.clientY - box.y) / box.height) * H]
    const at = [X - leftX.now, X + rightX.now]
    ;[left, right].forEach((it, index) => {
      if (Math.hypot(x - at[index]!, y - Y) < R * 1.5) it.push(Math.atan2(y - Y, x - at[index]!), 7)
    })
    if (Math.abs(x - X) < 16) bend.speed += (x < X ? 1 : -1) * 150
    wake()
  }
</script>

<svg class={{ tall }} viewBox="0 0 {W} {H}" bind:this={svg} aria-hidden="true" onpointerdown={touch}>
  <path class="wall" stroke-width={THICK} />
  <path class="wall" stroke-width={THICK} />
  <path class="link" />
  <path class="arc" pathLength="100" stroke-dasharray="100" />
  {#each dots as _, index (index)}<circle class="dot" r="3.4" />{/each}
  <path class="body" />
  <path class="body" />
  <circle class="empty" />
</svg>

<style>
  svg { display: block; width: 100%; max-width: var(--wall, 24rem); margin-inline: auto; overflow: visible; touch-action: manipulation; }
  svg.tall { height: 100%; max-width: none; }
  .wall { fill: none; stroke: var(--stone); stroke-linecap: round; }
  .link, .arc { fill: none; stroke: var(--text); stroke-width: 3.5; stroke-linecap: round; }
  .body { fill: var(--text); }
  .empty { fill: none; stroke: var(--control); stroke-width: 2; stroke-dasharray: 5 6; stroke-linecap: round; }
  .dot { fill: var(--bg); stroke: var(--text); stroke-width: 2.6; }
  @media (forced-colors: active) {
    .wall { stroke: GrayText; }
    .link, .arc { stroke: CanvasText; }
    .body { fill: CanvasText; }
  }
</style>
