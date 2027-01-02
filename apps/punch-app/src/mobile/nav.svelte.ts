// Each screen is one entry in the history of the web view, so the back gesture
// of the system works by itself. The history also survives the page of a
// terminal, which takes the place of this one.
import { tick } from 'svelte'

export type Tab = 'home' | 'devices' | 'history' | 'settings'
export type Screen =
  | { at: Tab }
  | { at: 'send'; to?: string }
  /** What the code is for, if the person came from there. Any code works. */
  | { at: 'receive'; for?: 'chat' | 'ports' }
  | { at: 'chat' | 'terminal' | 'ports' | 'pair' | 'network' | 'vibration' | 'guide' | 'text' | 'tv' }
  | { at: 'session' | 'device' | 'remote'; id: string }
  /** Several sessions that were started together. */
  | { at: 'several'; group: string }
  | { at: 'edit'; what: 'name' | 'server' | 'relay' }
  | { at: 'edit'; what: 'device'; id: string }

type Entry = { screen: Screen; depth: number }

const TABS = ['home', 'devices', 'history', 'settings']
const isEntry = (it: unknown): it is Entry =>
  typeof it === 'object' && it !== null && 'screen' in it && 'depth' in it

class Nav {
  #entry = $state<Entry>({ screen: { at: 'home' }, depth: 0 })
  /** Changes with every step, also between two screens of the same kind. */
  step = $state(0)
  /** Deeper, back, or to a place next to it. */
  way = $state<'in' | 'out' | 'side'>('side')

  get now(): Screen {
    return this.#entry.screen
  }

  get isTab(): boolean {
    return TABS.includes(this.now.at)
  }

  start() {
    if (isEntry(history.state)) this.#entry = history.state
    else history.replaceState($state.snapshot(this.#entry), '')
    const popped = (event: PopStateEvent) => {
      if (isEntry(event.state)) this.#show(event.state)
    }
    addEventListener('popstate', popped)
    return () => removeEventListener('popstate', popped)
  }

  #show(entry: Entry) {
    const deeper = entry.depth - this.#entry.depth
    const tabs = this.isTab && TABS.includes(entry.screen.at)
    this.way = tabs || !deeper ? 'side' : deeper > 0 ? 'in' : 'out'
    this.#entry = entry
    this.step++
    // Whoever cannot see the screen hears its title.
    void tick().then(() => document.querySelector<HTMLElement>('main h1')?.focus())
  }

  go(screen: Screen) {
    const entry = { screen, depth: this.#entry.depth + 1 }
    history.pushState(entry, '')
    this.#show(entry)
  }

  /** The screen that is there now does not come back. */
  replace(screen: Screen) {
    const entry = { screen, depth: this.#entry.depth }
    history.replaceState(entry, '')
    this.#show(entry)
  }

  back() {
    if (this.#entry.depth > 0) history.back()
    else this.replace({ at: 'home' })
  }

  /** Back to the start, whatever was opened on the way. */
  home() {
    if (this.#entry.depth > 0) history.go(-this.#entry.depth)
    else if (this.now.at !== 'home') this.replace({ at: 'home' })
  }

  /** From every tab, back leads to the first one. */
  tab(at: Tab) {
    if (at === this.now.at) return
    if (at === 'home') this.home()
    else if (this.#entry.depth === 0) this.go({ at })
    else this.replace({ at })
  }
}

export const nav = new Nav()
