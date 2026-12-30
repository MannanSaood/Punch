// One clock for everything that moves. It runs only while something needs it,
// and the system stops it while nobody can see the window.

const quiet = matchMedia('(prefers-reduced-motion: reduce)')
/** The person asked the system for less movement. */
export const still = () => quiet.matches

/** Returns whether it still moves. Times are in seconds. */
export type Frame = (step: number, now: number) => boolean

const frames = new Set<Frame>()
let last = 0
let asked = 0

function turn(time: number) {
  const now = time / 1000
  // After a pause, everything goes on from where it was.
  const step = Math.min(now - last || 0, 0.034)
  last = now
  for (const frame of [...frames]) if (!frame(step, now)) frames.delete(frame)
  asked = frames.size ? requestAnimationFrame(turn) : 0
}

/** Calls this before each picture, until it says that it is done. */
export function animate(frame: Frame) {
  frames.add(frame)
  if (!asked) {
    last = performance.now() / 1000
    asked = requestAnimationFrame(turn)
  }
  return () => void frames.delete(frame)
}

// ─── Sleep ───

// Small movements that mean nothing stop when nobody touched the app for a
// while, so that an open window costs no power.
const REST = 30
let touched = performance.now()
const sleepers = new Set<() => void>()
export const awake = () => performance.now() - touched < REST * 1000
export function onwake(work: () => void) {
  sleepers.add(work)
  return () => void sleepers.delete(work)
}
for (const it of ['pointermove', 'pointerdown', 'keydown', 'focus'])
  addEventListener(it, () => {
    const slept = !awake()
    touched = performance.now()
    if (slept) sleepers.forEach((work) => work())
  }, { passive: true })

// ─── Springs ───

/** A number that swings to where it should be. */
export class Spring {
  speed = 0
  to: number
  constructor(public now: number, private pull = 170, private brake = 15) {
    this.to = now
  }

  step(time: number): boolean {
    // Small steps, or a stiff spring would run away.
    for (let left = time; left > 0; left -= 1 / 120) {
      const part = Math.min(left, 1 / 120)
      this.speed += ((this.to - this.now) * this.pull - this.speed * this.brake) * part
      this.now += this.speed * part
    }
    const moves = Math.abs(this.to - this.now) > 0.002 || Math.abs(this.speed) > 0.01
    if (!moves) this.jump()
    return moves
  }

  jump(to = this.to) {
    this.now = this.to = to
    this.speed = 0
  }
}
