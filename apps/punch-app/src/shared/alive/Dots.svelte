<script lang="ts">
  // A field of dots that fills its place. They grow under a finger, and settle
  // when it goes. Only decoration, like `Shape`.
  import { onMount } from 'svelte'
  import { animate, Spring, still } from './motion.ts'

  /** `invites`: light in the middle until somebody touches it. */
  let { invites = false, quiet = false }: { invites?: boolean; quiet?: boolean } = $props()

  const GAP = 25
  const REACH = 135
  const WAVE = 0.55
  type Light = { x: number; y: number; toX: number; toY: number; glow: Spring }

  let canvas: HTMLCanvasElement
  let [wide, high, sharp, color] = [0, 0, 1, '']
  const lights = new Map<number, Light>()
  let rings: { x: number; y: number; age: number }[] = []

  /** From the edges of the field. */
  export function touch(id: number, x: number, y: number) {
    let it = lights.get(id)
    if (!it) lights.set(id, (it = { x, y, toX: x, toY: y, glow: new Spring(0, 260, 20) }))
    it.glow.to = 1
    it.toX = x
    it.toY = y
    wake()
  }
  export function lift(id: number) {
    const it = lights.get(id)
    if (it) it.glow.to = 0
    wake()
  }
  /** A wave goes out from there, because something was clicked. */
  export function ring(x: number, y: number) {
    if (still()) return
    rings.push({ x, y, age: 0 })
    wake()
  }

  const gone = (it: Light) => !it.glow.to && it.glow.now < 0.01
  function frame(step: number) {
    let moves = false
    for (const [id, it] of lights) {
      const near = Math.min(1, step * 28)
      it.x += (it.toX - it.x) * near
      it.y += (it.toY - it.y) * near
      moves = it.glow.step(step) || Math.hypot(it.toX - it.x, it.toY - it.y) > 0.2 || moves
      if (gone(it)) lights.delete(id)
    }
    for (const it of rings) it.age += step / WAVE
    rings = rings.filter((it) => it.age < 1)
    draw()
    return moves || rings.length > 0
  }
  function wake() {
    if (!still()) return void animate(frame)
    for (const [id, it] of lights) {
      it.glow.jump()
      it.x = it.toX
      it.y = it.toY
      if (gone(it)) lights.delete(id)
    }
    draw()
  }

  function draw() {
    const to = canvas?.getContext('2d')
    if (!to || !wide) return
    to.setTransform(sharp, 0, 0, sharp, 0, 0)
    to.clearRect(0, 0, wide, high)
    to.fillStyle = color
    const [columns, rows] = [Math.floor((wide - 8) / GAP), Math.floor((high - 8) / GAP)]
    const [left, top] = [(wide - (columns - 1) * GAP) / 2, (high - (rows - 1) * GAP) / 2]
    for (let row = 0; row < rows; row += 1)
      for (let column = 0; column < columns; column += 1) {
        const [x, y] = [left + column * GAP, top + row * GAP]
        let [most, moveX, moveY] = [0, 0, 0]
        for (const it of lights.values()) {
          const [awayX, awayY] = [x - it.x, y - it.y]
          const far = Math.hypot(awayX, awayY)
          const close = Math.max(0, 1 - far / REACH) * Math.max(0, it.glow.now)
          if (close <= 0) continue
          // Those around it make room.
          const push = (close * Math.max(0, 1 - close) * 34) / (far || 1)
          moveX += awayX * push
          moveY += awayY * push
          most = Math.max(most, close)
        }
        for (const it of rings) {
          const far = Math.abs(Math.hypot(x - it.x, y - it.y) - 20 - it.age * 170)
          most = Math.max(most, Math.max(0, 1 - far / 34) * (1 - it.age) * 0.6)
        }
        to.globalAlpha = Math.min(1, 0.2 + 0.8 * most ** 0.8)
        to.beginPath()
        to.arc(x + moveX, y + moveY, 1.6 + 8.5 * most ** 1.5, 0, 7)
        to.fill()
      }
  }

  function middle() {
    if (invites && !quiet) touch(-1, wide / 2, high / 2)
    else lift(-1)
  }
  $effect(middle)
  onMount(() => {
    const sizes = new ResizeObserver(() => {
      ;[wide, high] = [canvas.clientWidth, canvas.clientHeight]
      sharp = Math.min(devicePixelRatio, 3)
      canvas.width = wide * sharp
      canvas.height = high * sharp
      color = getComputedStyle(canvas).color
      const it = lights.get(-1)
      if (it) [it.x, it.y] = [wide / 2, high / 2]
      middle()
      draw()
    })
    sizes.observe(canvas)
    return () => sizes.disconnect()
  })
</script>

<canvas bind:this={canvas} class={{ quiet }} aria-hidden="true"></canvas>

<style>
  canvas { position: absolute; inset: 0; width: 100%; height: 100%; color: var(--text); pointer-events: none; transition: opacity .3s; }
  .quiet { opacity: .35; }
</style>
