// Round shapes with waves that turn, some of them into each other. Whoever
// drags one of them turns all of them, and a touch makes it give way.
import { animate, awake, onwake, Spring, still } from './motion.ts'

/** How far the second one is turned, if it lies at the angle `lean` from the
 * first: where they meet, a wave of one is between two waves of the other. */
export const meshed = (count: number, lean: number, turn: number) => lean + Math.PI - (Math.PI - count * (lean - turn)) / count

export class Gears {
  /** What turns, and what gets smaller under a finger. */
  lines: SVGElement[] = []
  places: HTMLElement[] = []
  /** How fast they turn when nobody touches them. */
  rest = 0.07
  /** It was turned just now, so the click at the end means nothing. */
  dragged = false
  #sizes: Spring[]
  #ways: number[]
  #turns: (turn: number) => number[]
  #turn = 0.2
  #speed = still() ? 0 : 2.4
  #held: { index: number; at: number; far: number } | undefined

  /** `ways` says for each of them which way round it goes: 1 or -1. */
  constructor(ways: number[], turns: (turn: number) => number[]) {
    this.#ways = ways
    this.#turns = turns
    this.#sizes = ways.map(() => new Spring(still() ? 1 : 0.7, 260, 13))
    for (const it of this.#sizes) it.to = 1
  }

  draw() {
    const turns = this.#turns(this.#turn)
    this.lines.forEach((it, index) => it?.setAttribute('transform', `rotate(${((turns[index]! * 180) / Math.PI).toFixed(2)})`))
    this.places.forEach((it, index) => it && (it.style.scale = this.#sizes[index]!.now.toFixed(4)))
  }

  #frame = (step: number) => {
    if (!this.#held?.far) {
      this.#speed += ((awake() ? this.rest : 0) - this.#speed) * Math.min(step * 2.2, 1)
      this.#turn += this.#speed * step
    }
    const swings = this.#sizes.map((it) => it.step(step)).some(Boolean)
    this.draw()
    return swings || !!this.#held || Math.abs(this.#speed) > 0.004
  }

  wake() {
    if (!still()) return void animate(this.#frame)
    for (const it of this.#sizes) it.jump()
    this.draw()
  }

  /** Turns all of them a little. */
  kick(by: number) {
    if (still()) return
    this.#speed = Math.max(-9, Math.min(9, this.#speed + by))
    this.wake()
  }

  grow(index: number, to: number) {
    this.#sizes[index]!.to = to
    this.wake()
  }

  /** Where the pointer is, as an angle around the middle of what it holds. */
  #around(event: PointerEvent, index: number) {
    const box = this.places[index]!.getBoundingClientRect()
    return Math.atan2(event.clientY - box.y - box.height / 2, event.clientX - box.x - box.width / 2)
  }

  hold(event: PointerEvent, index: number) {
    if (still()) return
    this.#held = { index, at: this.#around(event, index), far: 0 }
    this.#sizes[index]!.to = 0.92
    this.#speed += this.#ways[index]! * 1.6
    this.wake()
  }

  #drag = (event: PointerEvent) => {
    const held = this.#held
    if (!held) return
    const at = this.#around(event, held.index)
    let by = at - held.at
    if (by > Math.PI) by -= Math.PI * 2
    if (by < -Math.PI) by += Math.PI * 2
    held.at = at
    held.far += Math.abs(by)
    by *= this.#ways[held.index]!
    this.#turn += by
    this.#speed = this.#speed * 0.7 + by * 60 * 0.3
  }

  #letGo = () => {
    if (!this.#held) return
    this.dragged = this.#held.far > 0.35
    this.#sizes[this.#held.index]!.to = 1
    this.#held = undefined
    this.#speed = Math.max(-9, Math.min(9, this.#speed))
    setTimeout(() => (this.dragged = false))
  }

  /** Call it when they are in the page. What it returns ends all of it. */
  start() {
    const stop = onwake(() => this.wake())
    addEventListener('pointermove', this.#drag)
    addEventListener('pointerup', this.#letGo)
    addEventListener('pointercancel', this.#letGo)
    this.wake()
    return () => {
      stop()
      // The clock forgets it.
      animate(this.#frame)()
      removeEventListener('pointermove', this.#drag)
      removeEventListener('pointerup', this.#letGo)
      removeEventListener('pointercancel', this.#letGo)
    }
  }
}
