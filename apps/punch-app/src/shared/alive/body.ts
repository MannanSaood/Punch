// Soft bodies. A shape is a list of distances from its middle, one for each
// direction, and each of them is a spring that also pulls at its neighbours. So
// every shape can become every other one, and a push runs through all of it.

const COUNT = 72
const FULL = Math.PI * 2
const angle = (index: number) => (index / COUNT) * FULL - Math.PI / 2

function form(distance: (angle: number) => number, rounds = 0): Float64Array {
  let all = Float64Array.from({ length: COUNT }, (_, index) => distance(angle(index)))
  for (let round = 0; round < rounds; round += 1)
    all = all.map((it, index) => (it * 2 + all[(index + 1) % COUNT]! + all[(index + COUNT - 1) % COUNT]!) / 4)
  return all
}
const petals = (count: number, deep: number) => form((it) => 1 - deep + deep * Math.cos(count * (it + Math.PI / 2)))
function corners(count: number, size: number, rounds: number) {
  const part = FULL / count
  return form((it) => {
    const along = (((it + Math.PI / 2) % part) + part) % part
    return (size * Math.cos(part / 2)) / Math.cos(along - part / 2)
  }, rounds)
}

const FORMS = {
  circle: form(() => 0.94),
  square: form((it) => 0.9 * (Math.abs(Math.cos(it)) ** 5 + Math.abs(Math.sin(it)) ** 5) ** -0.2, 2),
  clover: petals(4, 0.13),
  cookie: petals(6, 0.065),
  flower: petals(8, 0.07),
  sun: petals(12, 0.065),
  gem: corners(5, 1.1, 10),
  triangle: corners(3, 1.32, 26),
  pill: form((it) => 1.02 / (Math.abs(Math.cos(it - 0.7)) ** 2.6 + Math.abs(Math.sin(it - 0.7) * 1.5) ** 2.6) ** (1 / 2.6)),
}
export type Form = keyof typeof FORMS

const OWN: Form[] = ['clover', 'cookie', 'flower', 'square', 'gem', 'triangle', 'pill', 'sun']
/** Every name has a shape, which is the same on all devices. That helps to find
 * one in a list, and proves nothing: others may have the same one. */
export function formOf(name: string): Form {
  let sum = 7
  for (const it of name) sum = (sum * 31 + it.codePointAt(0)!) >>> 0
  return OWN[(sum ^ (sum >>> 13)) % OWN.length]!
}

const PULL = 300
const NEAR = 700
const BRAKE = 13

export class Body {
  #now: Float64Array
  #speed = new Float64Array(COUNT)
  #form: Form

  /** `size` is how large it starts, so that it can grow into its place. */
  constructor(form: Form, size = 1) {
    this.#form = form
    this.#now = FORMS[form].map((it) => it * size)
  }

  become(form: Form) {
    this.#form = form
  }

  /** Pushes it in from a side, given as an angle. */
  push(from: number, force = 5) {
    for (let index = 0; index < COUNT; index += 1) {
      const near = Math.cos(angle(index) - from)
      this.#speed[index]! += near > 0 ? -force * near ** 3 : force * 0.25 * near ** 2
    }
  }

  /** `life` is how much it breathes, from 0 to 1. */
  step(time: number, life = 0, now = 0): boolean {
    const goal = FORMS[this.#form]
    let moves = life > 0
    for (let left = time; left > 0; left -= 1 / 120) {
      const part = Math.min(left, 1 / 120)
      const before = this.#now.slice()
      for (let index = 0; index < COUNT; index += 1) {
        const at = angle(index)
        const breath = life * (0.026 * Math.sin(now * 1.9 + 2 * at) + 0.018 * Math.sin(now * 1.3 - 3 * at))
        const off = goal[index]! * (1 + breath) - before[index]!
        // What the neighbours do counts too, beyond what the shape itself asks for.
        const next = (index + 1) % COUNT
        const other = (index + COUNT - 1) % COUNT
        const pull = off * PULL + NEAR * (goalless(before, goal, next) + goalless(before, goal, other) - 2 * goalless(before, goal, index))
        this.#speed[index] = this.#speed[index]! + (pull - this.#speed[index]! * BRAKE) * part
        this.#now[index] = before[index]! + this.#speed[index]! * part
        if (Math.abs(off) > 0.001 || Math.abs(this.#speed[index]!) > 0.01) moves = true
      }
    }
    if (!moves) this.settle()
    return moves
  }

  /** How far it reaches into a direction, compared with its size. */
  far(to: number): number {
    return this.#now[Math.round(((to + Math.PI / 2) / FULL) * COUNT + COUNT) % COUNT]!
  }

  settle() {
    this.#now = FORMS[this.#form].slice()
    this.#speed.fill(0)
  }

  /** The outline, for the `d` of a path. */
  path(x: number, y: number, size: number, wide = 1): string {
    const point = (index: number) => {
      const at = angle(index % COUNT)
      const far = Math.max(this.#now[index % COUNT]!, 0.05) * size
      return [x + Math.cos(at) * far * wide, y + (Math.sin(at) * far) / wide] as const
    }
    const cut = (it: number) => it.toFixed(2)
    let [before, line] = [point(0), '']
    for (let index = 1; index <= COUNT + 1; index += 1) {
      const next = point(index)
      const middle = `${cut((before[0] + next[0]) / 2)} ${cut((before[1] + next[1]) / 2)}`
      line += index === 1 ? `M${middle}` : `Q${cut(before[0])} ${cut(before[1])} ${middle}`
      before = next
    }
    return `${line}Z`
  }
}

const goalless = (now: Float64Array, goal: Float64Array, index: number) => now[index]! - goal[index]!

/** The outline of a round thing with soft waves, around 0. `size` is its
 * outermost point, and one wave points along the x axis. */
export function waves(count: number, size: number, high: number): string {
  const steps = count * 20
  let line = ''
  for (let step = 0; step < steps; step += 1) {
    const at = (step / steps) * FULL
    const far = size - high + high * Math.cos(count * at)
    line += `${step ? 'L' : 'M'}${(far * Math.cos(at)).toFixed(2)} ${(far * Math.sin(at)).toFixed(2)}`
  }
  return `${line}Z`
}
