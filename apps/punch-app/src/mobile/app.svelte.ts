import { tick } from 'svelte'
import { SvelteSet } from 'svelte/reactivity'
import * as api from '../shared/api.ts'
import { isOver, visible } from '../shared/format.ts'
import { Punch } from '../shared/state.svelte.ts'
import type { Problem, Session, SessionState, Target } from '../shared/types.ts'
import { formOf, type Form } from '../shared/alive/body.ts'
import type { How } from '../shared/alive/Wall.svelte'
import { nav } from './nav.svelte.ts'
import { say } from './text.ts'

export const punch = new Punch()

/** What went wrong with the last tap, and a question about mobile data. */
export const ui = $state<{
  problem: string
  data: { size: number; go: () => void } | null
  /** The code that was typed last, in case the connection is lost. */
  code: string
  /** The code that the next form starts with. */
  again: string
}>({ problem: '', data: null, code: '', again: '' })

/** Sessions that may use a relay although "Direct only" is on. */
export const relayed = new Set<string>()

/** Does something after a tap, and shows what goes wrong. */
export async function run(work: () => Promise<unknown>) {
  ui.problem = ''
  try {
    await work()
  } catch (it) {
    ui.problem = words(api.problem(it)).join('. ')
  }
}

/** A title and an explanation. */
export function words(problem: Problem): [string, string] {
  // The rest comes from Rust, where a message starts in lower case.
  const message = visible(problem.message)
  return say.problems[problem.code] ?? [message.charAt(0).toUpperCase() + message.slice(1), '']
}

/** The shape of this phone, and whether this is the version without touching and notifications. */
export const here = $state<{ name: string; form: Form; basic: boolean }>({ name: '', form: 'circle', basic: false })
export const loadHere = () =>
  run(async () => {
    const it = await api.thisDevice()
    here.name = visible(it.name)
    here.basic = it.basic
    here.form = formOf(here.name)
  })

/** What the drawing of a connection has to show. */
export function drawing(session: Session): { how: How; mine: Form; theirs: Form; flow?: 'in' | 'out' | 'both' } {
  const forms = { mine: here.form, theirs: session.peer || session.guest ? formOf(session.peer?.name ?? session.guest ?? '') : ('circle' as Form) }
  switch (session.state.is) {
    case 'calling': return { how: 'look', ...forms }
    case 'asking': return { how: 'ask', ...forms }
    case 'question': return { how: 'offer', ...forms }
    case 'trying': return { how: 'knock', ...forms }
    case 'running': {
      const flow = session.kind === 'send' || session.kind === 'send_clipboard' ? 'out' : session.kind === 'receive' || session.kind === 'receive_clipboard' ? 'in' : session.streams ? 'both' : undefined
      return { how: session.connection === 'relay' ? 'relay' : 'direct', flow, ...forms }
    }
    case 'code':
    case 'preparing': return { how: 'alone', ...forms }
    default: return { how: 'over', ...forms }
  }
}

export const deviceName = (id: string) => {
  const device = punch.devices.find((it) => it.id === id)
  return device ? visible(device.name) : say.otherSide
}

/** Who is on the other side, never more than what is known. */
export function who(session: Session): string {
  if (session.peer) return visible(session.peer.name)
  // Never like the name of a paired device: they typed it themselves.
  if (session.guest) return `\u201c${visible(session.guest)}\u201d`
  if (session.group) return say.group.someone
  if (session.kind === 'chat' || session.kind === 'pair' || session.kind === 'open') return say.otherSide
  return session.kind === 'receive' || session.kind === 'use_port' ? say.giver : say.someone
}

/** What a session is about, in a few words. */
export function subject(session: Session): string {
  switch (session.kind) {
    case 'send':
    case 'receive': {
      const [first] = session.files
      if (!first) return session.kind === 'send' ? say.transfer.sending : say.transfer.receiving
      return session.files.length === 1 ? visible(first.name) : say.transfer.files(session.files.length)
    }
    case 'share_port':
    case 'use_port': {
      if (!session.port) return say.ports.title
      const number = say.ports.port(session.port.port, session.port.protocol)
      return session.port.name ? `${number}, ${visible(session.port.name)}` : number
    }
    case 'chat':
      return say.chat.title
    case 'terminal':
    case 'hosted_terminal':
      return say.terminal
    case 'media':
    case 'pointer':
    case 'hosted_pointer':
      return say.device.touchpad
    case 'phone':
    case 'hosted_phone':
    case 'tv':
      return say.screen.title
    case 'pair':
      return say.pair.title
    case 'send_clipboard':
    case 'receive_clipboard':
      return say.clipboard
    case 'collect':
      return say.group.collect
    case 'hand_out':
      return say.group.handOut
    case 'open':
      return say.receive.checking
  }
}

export const active = () => punch.sessions.filter((it) => !isOver(it))
/** Everybody in a group, without the code of it. Devices are always in the same
 * order, and people in the order in which they came. */
export const together = (group: string) => {
  const all = punch.sessions.filter((it) => it.group === group && it.id !== group)
  return all.some((it) => !it.peer) ? all : all.toSorted((a, b) => who(a).localeCompare(who(b)))
}
export const find = (id: string) => punch.sessions.find((it) => it.id === id)
/** The code, while it can be used. */
export const codeOf = (state: SessionState) => (state.is === 'code' ? state.code : '')

/** Starts something and shows it. A form does not come back afterwards, but a
 * list does. */
export const start = (work: () => Promise<string>, from: 'form' | 'list' = 'form') =>
  run(async () => {
    const id = await work()
    if (from === 'form') nav.replace({ at: 'session', id })
    else nav.go({ at: 'session', id })
  })

/** Asks first if this could cost money. */
export async function mind(size: number, go: () => void) {
  const { warn_mobile_data } = await api.settings()
  if (size > 0 && warn_mobile_data && (await api.isMetered())) ui.data = { size, go }
  else go()
}

export function sendPicked(to: Target) {
  const picked = $state.snapshot(punch.picked)
  const size = picked.reduce((sum, it) => sum + it.file.size, 0)
  return run(() =>
    mind(size, () =>
      start(async () => {
        const id = await api.send(picked.map((it) => it.id), to)
        punch.picked = []
        return id
      }),
    ),
  )
}

/** The files that are picked, for whoever comes with one code. */
export function handOutPicked() {
  const picked = $state.snapshot(punch.picked)
  const size = picked.reduce((sum, it) => sum + it.file.size, 0)
  return run(() =>
    mind(size, () =>
      void run(async () => {
        const group = await api.handOut(picked.map((it) => it.id))
        punch.picked = []
        // Or the screen that goes away still sees them, and forgets them.
        await tick()
        nav.replace({ at: 'several', group })
      }),
    ),
  )
}

/** To one or more paired devices. Each gets a copy of its own. */
export function sendPickedTo(devices: string[]) {
  const [id] = devices
  if (id && devices.length === 1) return sendPicked({ with: 'device', id })
  const picked = $state.snapshot(punch.picked)
  const size = picked.reduce((sum, it) => sum + it.file.size, 0)
  return run(() =>
    mind(size * devices.length, () =>
      void run(async () => {
        const group = await api.sendToAll(picked.map((it) => it.id), devices)
        punch.picked = []
        await tick()
        nav.replace({ at: 'several', group })
      }),
    ),
  )
}

/** Back to where this one is among others, or home. */
const leave = (id: string) => (find(id)?.group ? nav.back() : nav.home())

/** What somebody stopped here. It still takes a moment to end, and longer over a
 * relay. */
export const stopping = new SvelteSet<string>()
export const stop = (id: string) =>
  run(async () => {
    stopping.add(id)
    try {
      await api.stop(id)
    } catch (it) {
      stopping.delete(id)
      throw it
    }
  })

/** Leaves at once. What runs is stopped, and its row goes once it ended. */
export const stopAndLeave = (id: string) => {
  leave(id)
  return stop(id)
}

/** The person has seen how it ended. */
export const finish = (id: string) =>
  run(async () => {
    leave(id)
    // The screen of all of them still shows it.
    if (!find(id)?.group) await api.dismiss(id)
  })
