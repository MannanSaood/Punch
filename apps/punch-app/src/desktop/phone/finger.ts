// The mouse and the keyboard of this computer, as a finger on a phone.
import type { PhoneInput, PhoneKey } from '../../shared/types.ts'

export type Box = { left: number; top: number; width: number; height: number }

const part = (at: number, from: number, length: number) => Math.round(Math.min(Math.max((at - from) / length, 0), 1) * 65535)
export const spot = (box: Box, x: number, y: number) => ({ x: part(x, box.left, box.width), y: part(y, box.top, box.height) })

/** Turns the wheel into a finger that pushes the page, and lifts it when it stops. */
export class Wheel {
  #at?: { x: number; y: number }
  #rest?: ReturnType<typeof setTimeout>
  #send: (it: PhoneInput) => void
  constructor(send: (it: PhoneInput) => void) {
    this.#send = send
  }

  turn(box: Box, x: number, y: number, by: { x: number; y: number }) {
    const before = this.#at
    const next = before && { x: before.x - by.x, y: before.y - by.y }
    const inside = next && next.x > box.left && next.x < box.left + box.width && next.y > box.top && next.y < box.top + box.height
    if (!next || !inside) {
      // At the edge, the finger starts again where the pointer is.
      this.stop(box)
      this.#at = { x, y }
      this.#send({ do: 'touch', phase: 'down', ...spot(box, x, y) })
      if (before) return
      this.#at = { x: x - by.x, y: y - by.y }
    } else this.#at = next
    this.#send({ do: 'touch', phase: 'move', ...spot(box, this.#at.x, this.#at.y) })
    clearTimeout(this.#rest)
    this.#rest = setTimeout(() => this.stop(box), 120)
  }

  stop(box: Box) {
    clearTimeout(this.#rest)
    if (this.#at) this.#send({ do: 'touch', phase: 'up', ...spot(box, this.#at.x, this.#at.y) })
    this.#at = undefined
  }
}

const KEYS: Record<string, PhoneKey> = {
  Enter: 'enter', Backspace: 'backspace', Delete: 'delete', Escape: 'back',
  ArrowLeft: 'left', ArrowRight: 'right', ArrowUp: 'up', ArrowDown: 'down',
}
export const keyOf = (key: string): PhoneKey | undefined => (Object.hasOwn(KEYS, key) ? KEYS[key] : undefined)

/** As much as goes there at once, and no keys hidden in it. */
export function typed(text: string): PhoneInput[] {
  const all: PhoneInput[] = []
  for (const [index, line] of text.replaceAll('\r', '').split('\n').entries()) {
    if (index) all.push({ do: 'key', key: 'enter' })
    const clean = [...line.replaceAll('\t', ' ')].filter((it) => !/\p{Cc}/u.test(it))
    for (let from = 0; from < clean.length; from += 200) all.push({ do: 'type', text: clean.slice(from, from + 200).join('') })
  }
  return all
}
