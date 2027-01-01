import * as api from './api.ts'
import type { AppEvent, Device, Message, Offered, Overview, Picked, Problem, Session } from './types.ts'

/** Everything that the pages show, kept up to date by the events. Use it once
 * in the main page. */
export class Punch {
  sessions = $state<Session[]>([])
  /** How many questions are open outside this page. */
  questions = $state<string[]>([])
  devices = $state<Device[]>([])
  messages = $state<Record<string, Message[]>>({})
  picked = $state<Picked[]>([])
  offered = $state<Offered | null>(null)
  problems = $state<Problem[]>([])
  dragging = $state(false)
  online = $state(false)
  /** Everything that was there already has arrived, so an empty list is empty. */
  started = $state(false)
  /** Hears what a terminal of this computer shows. */
  onwatched: (text: string) => void = () => {}

  start() {
    return api.listen({ overview: (all) => this.#replace(all), event: (it) => this.#heard(it) })
  }

  async loadDevices() {
    this.devices = await api.devices()
  }

  async loadMessages(session: string) {
    this.messages[session] = await api.messages(session)
  }

  #replace(all: Overview) {
    this.sessions = all.sessions
    this.questions = all.questions.map((it) => it.id)
    this.picked = all.picked
    this.offered = all.offered
    this.online = all.online
    void this.loadDevices()
    this.started = true
    for (const it of all.sessions) if (it.kind === 'chat') void this.loadMessages(it.id)
  }

  #heard(event: AppEvent) {
    switch (event.type) {
      case 'session': {
        const at = this.sessions.findIndex((it) => it.id === event.session.id)
        if (at < 0) this.sessions.push(event.session)
        else this.sessions[at] = event.session
        break
      }
      case 'session_removed':
        this.sessions = this.sessions.filter((it) => it.id !== event.id)
        delete this.messages[event.id]
        break
      case 'question':
        this.questions.push(event.question.id)
        break
      case 'question_closed':
        this.questions = this.questions.filter((it) => it !== event.id)
        break
      case 'message':
        // Not `??=` and `push`: that adds the first one to a list that no page sees.
        this.messages[event.session] = [...(this.messages[event.session] ?? []), event.message]
        break
      case 'watched':
        this.onwatched(event.text)
        break
      case 'picked':
        this.picked.push(...event.files)
        this.problems.push(...event.problems)
        break
      case 'offered':
        this.offered = event.text
        break
      case 'dragging':
        this.dragging = event.over
        break
      case 'devices':
        void this.loadDevices()
        break
      case 'reachable':
        this.online = event.online
        break
    }
  }
}
