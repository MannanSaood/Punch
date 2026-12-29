import type { Session } from '../shared/types.ts'

const SPAN = 5000

/** How fast something moves, from what was measured in the last seconds. */
export class Rate {
  #seen: { at: number; done: number }[] = []
  /** Bytes in a second. 0 as long as nobody can tell. */
  now = $state(0)

  add(progress: NonNullable<Session['progress']>, at = Date.now()) {
    const last = this.#seen.at(-1)
    if (last && progress.done < last.done) this.#seen = []
    this.#seen.push({ at, done: progress.done })
    while (this.#seen.length > 2 && at - this.#seen[0]!.at > SPAN) this.#seen.shift()
    const first = this.#seen[0]!
    const time = (at - first.at) / 1000
    this.now = time >= 0.8 ? (progress.done - first.done) / time : 0
  }

  left(progress: NonNullable<Session['progress']>) {
    return this.now > 0 ? Math.max(1, Math.round((progress.total - progress.done) / this.now)) : 0
  }
}
