import * as api from '../shared/api.ts'
import type { View } from '../shared/types.ts'
import { say } from './text.ts'

/** What paired devices say about themselves, asked for while a page shows it.
 * Missing means that nobody knows yet, `null` that it did not answer. */
export class Looks {
  /** Ids of the devices that can be reached. Missing until the first answer. */
  online = $state<string[]>()
  of = $state<Record<string, View | null>>({})

  near(id: string) {
    return this.online?.includes(id) ?? false
  }

  reach(id: string) {
    return !this.online ? say.devices.looking : this.near(id) ? say.devices.reachable : say.devices.away
  }

  /** Asks again and again until the page is gone. Only what is asked for with
   * `deep` costs a connection to the device. */
  watch(wanted: () => string[], deep: boolean) {
    let gone = false
    const ask = async () => {
      const online = await api.online().catch(() => undefined)
      if (gone) return
      this.online = online ?? this.online ?? []
      if (!deep) return
      await Promise.all(
        wanted().map(async (id) => {
          const view = this.online!.includes(id) ? await api.look(id).catch(() => null) : null
          if (!gone) this.of[id] = view
        }),
      )
    }
    void ask()
    const timer = setInterval(() => document.visibilityState === 'visible' && void ask(), 15_000)
    return () => {
      gone = true
      clearInterval(timer)
    }
  }
}
