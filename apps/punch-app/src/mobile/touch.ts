// What fingers do on the field that moves the pointer of a computer.
import type { Action, Button } from '../shared/types.ts'

/** Less than this is a finger that only trembles. */
const TREMBLES = 8
/** Longer is no tap. Also how soon the next one has to come to belong to it. */
const TAP = 250
/** How far two fingers go for one line. */
const LINE = 18
const BUTTONS: Button[] = ['left', 'right', 'middle']

type Finger = { x: number; y: number }

/** One finger moves the pointer, two scroll. A tap with one, two or three is the
 * left, the right or the middle button. A tap, and then a finger that stays and
 * moves, drags something. */
export class Touch {
  #fingers = new Map<number, Finger>()
  /** When the first finger came, and how many there were at most. */
  #began = 0
  #most = 0
  #moved = 0
  #tapped = -Infinity
  #drags = false
  #rest = { x: 0, y: 0 }
  #last = 0

  down(id: number, x: number, y: number, time: number): Action[] {
    if (!this.#fingers.size) {
      this.#began = this.#last = time
      this.#most = this.#moved = 0
      this.#rest = { x: 0, y: 0 }
    }
    this.#fingers.set(id, { x, y })
    this.#most = Math.max(this.#most, this.#fingers.size)
    return []
  }

  move(id: number, x: number, y: number, time: number): Action[] {
    const finger = this.#fingers.get(id)
    if (!finger) return []
    const [dx, dy] = [x - finger.x, y - finger.y]
    Object.assign(finger, { x, y })
    const far = Math.hypot(dx, dy)
    const before = this.#moved
    this.#moved += far
    if (this.#moved < TREMBLES) return []
    const all: Action[] = []
    if (this.#fingers.size === 1 && this.#most === 1) {
      if (before < TREMBLES && this.#began - this.#tapped < TAP) {
        this.#drags = true
        all.push({ do: 'press', button: 'left' })
      }
      // Slow is exact, and fast is far.
      const speed = far / Math.max(1, time - this.#last)
      const times = 1.2 + Math.min(speed * 1.6, 3.2)
      all.push(...this.#whole('move', dx * times, dy * times))
    } else if (this.#fingers.size === 2) {
      // What is on the screen there goes with the fingers. Each moves by itself.
      all.push(...this.#whole('scroll', -dx / 2 / LINE, -dy / 2 / LINE))
    }
    this.#last = time
    return all
  }

  up(id: number, time: number): Action[] {
    if (!this.#fingers.delete(id) || this.#fingers.size) return []
    if (this.#drags) return this.stop()
    if (time - this.#began > TAP || this.#moved >= TREMBLES) return []
    const button = BUTTONS[this.#most - 1]
    if (!button) return []
    this.#tapped = button === 'left' ? time : -Infinity
    return [{ do: 'press', button }, { do: 'release', button }]
  }

  /** Android took the fingers away, for a gesture of its own. */
  stop(): Action[] {
    const drags = this.#drags
    this.#fingers.clear()
    this.#drags = false
    this.#tapped = -Infinity
    return drags ? [{ do: 'release', button: 'left' }] : []
  }

  /** Only whole numbers arrive there, so what is left counts for the next. */
  #whole(what: 'move' | 'scroll', x: number, y: number): Action[] {
    const sum = { x: this.#rest.x + x, y: this.#rest.y + y }
    // Not -0, which is no number there.
    const now = { x: Math.trunc(sum.x) + 0, y: Math.trunc(sum.y) + 0 }
    this.#rest = { x: sum.x - now.x, y: sum.y - now.y }
    return now.x || now.y ? [{ do: what, ...now }] : []
  }
}

/** What a finger should feel of it: a click, something that it now holds or lets
 * go, and each line that goes by. The pointer itself moves without a sound. */
export function feels(actions: Action[]): 'press' | 'hold' | 'release' | 'tick' | undefined {
  const does = actions.map((it) => it.do)
  if (does.includes('press')) return does.includes('release') ? 'press' : 'hold'
  if (does.includes('release')) return 'release'
  return does.includes('scroll') ? 'tick' : undefined
}

const MOST = { move: 2000, scroll: 50 }

/** Sends one after the other, and puts together what waits meanwhile: a slow
 * network must not make the pointer late. */
export class Hands {
  #waiting: Action[] = []
  #busy = false
  #send: (action: Action) => Promise<unknown>

  constructor(send: (action: Action) => Promise<unknown>) {
    this.#send = send
  }

  do(...actions: Action[]) {
    for (const it of actions) {
      const last = this.#waiting.at(-1)
      if ((it.do === 'move' || it.do === 'scroll') && last?.do === it.do) {
        const most = MOST[it.do]
        const both = (a: number, b: number) => Math.max(-most, Math.min(most, a + b))
        Object.assign(last, { x: both(last.x, it.x), y: both(last.y, it.y) })
      } else this.#waiting.push({ ...it })
    }
    if (!this.#busy) void this.#go()
  }

  async #go() {
    this.#busy = true
    for (let it = this.#waiting.shift(); it; it = this.#waiting.shift()) await this.#send(it).catch(() => {})
    this.#busy = false
  }
}

/** What `changed()` in `keys.ts` says about a field, for another computer. */
export function typed(keys: string): Action[] {
  const all: Action[] = []
  for (const part of keys.match(/[\x7f\r]|[^\x7f\r]+/g) ?? [])
    if (part === '\x7f') all.push({ do: 'key', key: 'backspace' })
    else if (part === '\r') all.push({ do: 'key', key: 'enter' })
    else for (let text = [...part]; text.length; ) all.push({ do: 'type', text: text.splice(0, 200).join('') })
  return all
}
