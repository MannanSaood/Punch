// What does not need a screen, so that it can be tested.

export type Piece = { sound: boolean; key: boolean; /** In microseconds. */ time: number; data: Uint8Array }

/** One after the other, as `desktop/tv.rs` reads it. */
export function pack(pieces: Piece[]): Uint8Array {
  const HEAD = 13
  const all = new Uint8Array(pieces.reduce((sum, it) => sum + HEAD + it.data.length, 0))
  const view = new DataView(all.buffer)
  let at = 0
  for (const { sound, key, time, data } of pieces) {
    view.setUint32(at, data.length, true)
    view.setUint8(at + 4, (sound ? 1 : 0) | (key ? 2 : 0))
    view.setBigInt64(at + 5, BigInt(Math.round(time)), true)
    all.set(data, at + HEAD)
    at += HEAD + data.length
  }
  return all
}

/** As large as it can be there without another form. Encoders want even sizes. */
export function fit(width: number, height: number, most: { width: number; height: number }) {
  const scale = Math.min(1, most.width / width, most.height / height)
  const even = (it: number) => Math.max(2, Math.round((it * scale) / 2) * 2)
  return { width: even(width), height: even(height) }
}

/** The screen and the sound have clocks of their own. This turns their times into
 * ours, without the small pauses between them. */
export class Clock {
  #ahead: number | undefined

  /** All in microseconds. */
  at(time: number, now: number): number {
    if (this.#ahead === undefined || Math.abs(time + this.#ahead - now) > 150_000) this.#ahead = now - time
    return time + this.#ahead
  }
}
