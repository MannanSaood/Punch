// What a finger feels. Only a phone can do that, so the page there says how with
// `feelWith`, and everywhere else nothing happens. Whether somebody wants it is
// for Rust to know.
import type { Feel, HapticPart } from '../types.ts'

type Way = (part: HapticPart, what: Feel) => Promise<unknown>

/** In milliseconds. More often, and single steps become one long buzz. */
const APART = 32

/** Passes on what can still be felt as something of its own. */
export function gate(way: Way, clock = () => performance.now()) {
  let last = -Infinity
  let busy = false
  return (part: HapticPart, what: Feel) => {
    const now = clock()
    // A small step that is late means nothing any more. All others count.
    if (what === 'tick' && (busy || now - last < APART)) return
    last = now
    busy = true
    void way(part, what).catch(() => {}).finally(() => (busy = false))
  }
}

let through: ReturnType<typeof gate> | undefined
export const feelWith = (way: Way) => void (through = gate(way))
export const feel = (part: HapticPart, what: Feel) => through?.(part, what)
