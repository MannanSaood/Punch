import * as api from './api.ts'
import { isOver, visible } from './format.ts'
import type { Punch } from './state.svelte.ts'
import type { MediaKey } from './types.ts'

/** The keys for music and video of one computer. It connects with the first one
 * that is pressed. Call `watch` in an effect, and `end` when nobody sees the
 * keys any more. */
export class Remote {
  error = $state('')
  /** What was pressed before it was connected. */
  #waiting: MediaKey[] = []
  #id = $state('')
  #opening = false
  #gone = false
  #punch: Punch
  #device: string

  constructor(punch: Punch, device: string) {
    this.#punch = punch
    this.#device = device
  }

  get #session() {
    return this.#punch.media.find((it) => it.id === this.#id)
  }

  press(key: MediaKey) {
    this.error = ''
    if (this.#session?.state.is === 'running') return void this.#send(key)
    // A few at most: nobody wants to hear all of an impatient minute at once.
    if (this.#waiting.length < 5) this.#waiting.push(key)
    if (!this.#id && !this.#opening) void this.#open()
  }

  watch() {
    const it = this.#session
    if (!it) return
    if (it.state.is === 'running') for (const key of this.#waiting.splice(0)) void this.#send(key)
    else if (isOver(it)) {
      const lost = this.#waiting.splice(0).length > 0
      if (lost && it.state.is === 'failed') this.error = visible(it.state.error.message)
      else if (lost && it.state.is === 'declined') this.error = 'That computer cannot do this now.'
      this.#forget()
    }
  }

  end() {
    this.#gone = true
    if (this.#id) void api.stop(this.#id).catch(() => {})
  }

  async #open() {
    this.#opening = true
    try {
      this.#id = await api.openMedia(this.#device)
      if (this.#gone) this.end()
    } catch (thrown) {
      this.#fail(thrown)
    } finally {
      this.#opening = false
    }
  }

  async #send(key: MediaKey) {
    try {
      await api.pressMedia(this.#id, key)
    } catch (thrown) {
      // It ended at that moment. `watch` has not heard of it yet, or has already.
      if (api.problem(thrown).code !== 'unknown') return this.#fail(thrown)
      this.#waiting = [key]
      this.#id = ''
      void this.#open()
    }
  }

  #fail(thrown: unknown) {
    this.#waiting = []
    this.error = visible(api.problem(thrown).message)
  }

  #forget() {
    const id = this.#id
    this.#id = ''
    void api.dismiss(id).catch(() => {})
  }
}
