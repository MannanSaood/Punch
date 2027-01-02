// What the desktop pages share: which page is open, what was said last, and the
// facts that several of them need.
import { getContext, setContext, tick, untrack } from 'svelte'
import * as api from '../shared/api.ts'
import { isOver } from '../shared/format.ts'
import { Punch } from '../shared/state.svelte.ts'
import type { Desktop, Kind, Past, Problem, Session, ThisDevice, View } from '../shared/types.ts'
import { ended, sentence, who } from './words.ts'

export type Page =
  | 'home' | 'send' | 'several' | 'session' | 'devices' | 'device' | 'pair' | 'ports' | 'terminal' | 'watch' | 'chat'
  | 'history' | 'settings' | 'network' | 'guide'
/** `id` is a session, a group of them or a device, depending on the page. */
export type Place = { page: Page; id?: string }

const PARENT: Partial<Record<Page, Page>> = {
  send: 'home', several: 'home', guide: 'home', chat: 'home', terminal: 'home', ports: 'home', device: 'devices', pair: 'devices',
  watch: 'terminal', network: 'settings',
}
const OF_KIND: Record<Kind, Page> = {
  collect: 'home', hand_out: 'home',
  open: 'home', send: 'home', receive: 'home', share_port: 'ports', use_port: 'ports', chat: 'chat',
  terminal: 'terminal', hosted_terminal: 'terminal', media: 'devices', pointer: 'devices', hosted_pointer: 'devices', phone: 'devices', hosted_phone: 'devices', tv: 'devices', pair: 'devices', send_clipboard: 'devices',
  receive_clipboard: 'devices',
}

export class Desk {
  punch = new Punch()
  place = $state<Place>({ page: 'home' })
  /** For screen readers. */
  said = $state('')
  toast = $state('')
  /** Stays until the person closes it. */
  failure = $state('')
  here = $state<ThisDevice>()
  desktop = $state<Desktop>()
  /** False until the first answer of Rust. */
  ready = $state(false)
  /** Ids of the devices that can be reached now. Nothing if that is not known. */
  reachable = $state<string[]>()
  views = $state<Record<string, View | Problem | undefined>>({})
  past = $state<Past[]>()
  /** Counts sessions that ended, so that the history is read again. */
  over = $state(0)
  /** Who gets the files that are picked: devices, or nobody in particular. */
  to = $state<string[]>([])
  #seen = new Map<string, string>()
  /** Devices that are being asked now, and whether to ask them once more. */
  #looks = new Map<string, { again: boolean; done: Promise<void> }>()
  #timer: ReturnType<typeof setTimeout> | undefined

  session = (id = this.place.id) => this.punch.sessions.find((it) => it.id === id)
  /** Everybody in a group, without the code of it. Devices are always in the
   * same order, and people in the order in which they came. */
  together = (group = this.place.id) => {
    const all = this.punch.sessions.filter((it) => it.group && it.group === group && it.id !== group)
    return all.some((it) => !it.peer) ? all : all.toSorted((a, b) => who(a).localeCompare(who(b)))
  }
  /** The code of a group, if it has one. */
  host = (group = this.place.id) => {
    const it = this.session(group)
    return it?.group === it?.id ? it : undefined
  }
  device = (id = this.place.id) => this.punch.devices.find((it) => it.id === id)
  /** Whoever controls this computer now: at most one with a terminal and one with the pointer. */
  controllers = $derived(this.punch.sessions.filter((it) => (it.kind === 'hosted_terminal' || it.kind === 'hosted_pointer') && it.state.is === 'running'))
  hosted = $derived(this.controllers.find((it) => it.kind === 'hosted_terminal'))
  active = $derived(this.punch.sessions.filter((it) => !isOver(it)))
  /** The page above this one, or this one if there is none. */
  above = $derived.by((): Page => {
    const { page } = this.place
    return page === 'session' ? OF_KIND[this.session()?.kind ?? 'open'] : (PARENT[page] ?? page)
  })
  /** Which entry at the side belongs to this page. */
  section = $derived(PARENT[this.above] ?? this.above)

  /** `focus` moves the focus to the title, for shortcuts and for whatever the
   * person clicked on that is not there any more. */
  go(page: Page, id?: string, focus = true) {
    this.place = id === undefined ? { page } : { page, id }
    void tick().then(() => {
      document.getElementById('page')?.scrollTo(0, 0)
      if (focus) document.getElementById('title')?.focus()
    })
  }

  enterCode() {
    this.go('home', undefined, false)
    void tick().then(() => document.getElementById('code')?.focus())
  }

  /** The page changed by itself. Nobody may be left without a focus. */
  async settle() {
    await tick()
    const on = document.activeElement
    // A button that was just turned off loses it a moment later.
    if (on === document.body || on?.matches(':disabled')) document.getElementById('title')?.focus({ preventScroll: true })
  }

  say(text: string) {
    this.said = text
  }

  tell(text: string) {
    if (!text) return
    this.toast = text
    this.say(text)
    clearTimeout(this.#timer)
    this.#timer = setTimeout(() => (this.toast = ''), 6000)
  }

  fail(error: unknown) {
    this.failure = sentence(api.problem(error).message)
  }

  /** Does something, and shows what goes wrong. */
  run = async <T>(work: () => Promise<T>): Promise<T | undefined> => {
    this.failure = ''
    try {
      return await work()
    } catch (error) {
      this.fail(error)
      return undefined
    }
  }

  /** Starts something that becomes a session, and shows it. */
  async begin(work: () => Promise<string>) {
    const id = await this.run(work)
    if (id !== undefined) this.go('session', id)
  }

  async pick(to?: string, choose = api.chooseFiles) {
    if (to !== undefined) this.to = to ? [to] : []
    const chosen = await this.run(choose)
    if (!chosen?.length) return
    this.punch.picked.push(...chosen)
    if (this.place.page !== 'send') this.go('send')
  }

  async stop(session: Session) {
    await this.run(() => api.stop(session.id))
    await this.settle()
  }

  leave(session: Session) {
    // The page of all of them still shows it.
    if (session.group) return this.go('several', session.group)
    void api.dismiss(session.id).catch(() => {})
    this.go(OF_KIND[session.kind])
  }

  async loadHere() {
    this.here = await this.run(api.thisDevice)
  }

  async loadDesktop() {
    this.desktop = await api.desktop().catch(() => this.desktop)
  }

  async update() {
    const it = await this.run(api.update)
    if (it?.is === 'newest') this.tell('This is the newest Punch.')
    if (it?.is === 'by_hand') this.tell(`Punch ${it.version} is there. Get it where you got this one.`)
    await this.loadDesktop()
  }

  async loadPast() {
    this.past = (await this.run(api.history)) ?? this.past ?? []
  }

  async loadReachable() {
    const now = await api.online().catch(() => undefined)
    // The same answer again is no reason to ask every device again.
    if (now?.toSorted().join() !== this.reachable?.toSorted().join()) this.reachable = now
  }

  /**
   * What this computer may do on another device. Asks that device, and never
   * twice at the same time: each question is a connection, it can answer only one
   * after the other, and the server refuses a network that makes too many.
   */
  look(device: string): Promise<void> {
    const now = this.#looks.get(device)
    if (now) {
      now.again = true
      return now.done
    }
    const it = { again: false, done: Promise.resolve() }
    this.#looks.set(device, it)
    it.done = (async () => {
      do {
        it.again = false
        await this.#look(device)
      } while (it.again)
      this.#looks.delete(device)
    })()
    return it.done
  }

  async #look(device: string) {
    const ask = () => api.look(device).catch(api.problem)
    let view = await ask()
    // A connection can fail for a moment. This would be shown until the window
    // comes to the front again, so ask once more.
    if ('code' in view && (view.code === 'other' || view.code === 'lost')) {
      await new Promise((done) => setTimeout(done, 1000))
      view = await ask()
    }
    this.views[device] = view
  }

  /** It was here, and somebody closed it. */
  gone = (id = '') => this.#seen.has(id)

  /** Notices what ended while another page was open. Call it in an effect. */
  follow() {
    for (const it of this.punch.sessions) {
      const [before, now] = [this.#seen.get(it.id), it.state.is]
      this.#seen.set(it.id, now)
      if (before === now || !isOver(it)) continue
      untrack(() => {
        this.over += 1
        if (before !== undefined && ![it.id, it.group].includes(this.place.id ?? '')) this.tell(ended(it))
      })
    }
  }
}

const KEY = Symbol()
export const provide = (desk: Desk) => setContext(KEY, desk)
export const useDesk = () => getContext<Desk>(KEY)

export const mac = navigator.userAgent.includes('Mac')
/** A shortcut, as it is written on this system. */
export const keys = (key: string) => (mac ? `Cmd+${key}` : `Ctrl+${key}`)
export const PASTE = mac ? 'Control+Option+Shift+V' : 'Ctrl+Alt+Shift+V'
export const KILL = mac ? 'Control+Option+K' : 'Ctrl+Alt+K'
