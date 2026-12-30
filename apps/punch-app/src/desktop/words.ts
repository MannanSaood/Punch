// What the desktop pages call things. Only words, so that it can be tested
// without a window.
import { connection, isOver, visible } from '../shared/format.ts'
import type { Port, Problem, Protocol, Session, SharedPort } from '../shared/types.ts'

/** Messages of Rust are sometimes parts of a sentence. */
export function sentence(text: string): string {
  const whole = text.charAt(0).toUpperCase() + text.slice(1)
  return /[.!?]$/.test(whole) ? whole : `${whole}.`
}

const SYSTEMS: Record<string, string> = {
  windows: 'Windows', macos: 'macOS', linux: 'Linux', android: 'Android', ios: 'iOS',
}
export const system = (platform: string) => SYSTEMS[platform] ?? visible(platform)
export const isPhone = (platform: string) => platform === 'android' || platform === 'ios'

export const protocols: Record<Protocol, string> = { tcp: 'TCP', udp: 'UDP', both: 'TCP and UDP' }
export const portName = (it: Port | SharedPort) => `${it.port}${it.name ? `, ${visible(it.name)}` : ''}`

const count = (number: number, one: string) => `${number} ${one}${number === 1 ? '' : 's'}`
export const files = (all: { name: string }[]) =>
  all.length === 1 ? visible(all[0]!.name) : count(all.length, 'file')

export const who = (session: Session, other = 'the other device') =>
  session.peer ? visible(session.peer.name) : other

/** What a session is, for a list. */
export function title(session: Session): string {
  const { kind, port } = session
  if (kind === 'send') return `Sending ${files(session.files)}`
  if (kind === 'receive') return `Receiving ${files(session.files)}`
  if (kind === 'share_port') return `Sharing port ${port ? portName(port) : ''}`.trim()
  if (kind === 'use_port') return `Port ${port ? portName(port) : ''}`.trim()
  return {
    open: 'A code', chat: 'Chat', terminal: 'Terminal', hosted_terminal: 'Terminal on this computer', pair: 'Pairing',
  }[kind]
}

/** How a session is doing, for a list. */
export function status(session: Session): string {
  const { state } = session
  switch (state.is) {
    case 'preparing': return session.kind === 'send' ? 'Checking the file' : 'Starting'
    case 'code': return 'Waiting for the other device'
    case 'calling': return `Looking for ${who(session)}`
    case 'asking': return 'Waiting for approval'
    case 'question': return 'Punch asks you in a window of its own'
    case 'lost': return 'Connection lost. The code still works'
    case 'trying': return connection(session)
    case 'running': {
      const used = session.kind === 'share_port' ? (session.streams ? count(session.streams, 'connection') : 'Not used now') : ''
      return [connection(session), used].filter(Boolean).join(', ') || 'Running'
    }
    case 'done': return 'Done'
    case 'stopped': return 'Stopped'
    case 'declined': return 'Declined'
    case 'failed': return sentence(state.error.message)
  }
}

/** What to say when something ended while another page was open. */
export function ended(session: Session): string {
  const { state, kind } = session
  const what = files(session.files)
  if (kind === 'hosted_terminal') return `${who(session, 'The other device')} no longer controls this computer.`
  if (kind === 'terminal' || !isOver(session)) return ''
  if (state.is === 'failed') return `${title(session)}: ${sentence(state.error.message)}`
  if (state.is === 'done' && kind === 'send') return `${what} ${session.files.length === 1 ? 'was' : 'were'} sent.`
  if (state.is === 'done' && kind === 'receive') return `${what} ${session.files.length === 1 ? 'was' : 'were'} saved.`
  if (state.is === 'declined') return `${title(session)}: declined.`
  return `${title(session)}: ended.`
}

/** The title of a page about something that went wrong. */
export function trouble(problem: Problem, session?: Session): string {
  const other = session?.peer ? visible(session.peer.name) : 'The other device'
  switch (problem.code) {
    case 'invalid_code':
    case 'wrong_code': return 'That code is not correct'
    case 'cancelled_code': return 'This code was cancelled'
    case 'busy_code': return 'Another device is using this code'
    case 'nobody_waiting': return 'Nobody is waiting on that code'
    case 'other_left': return 'The other device left'
    case 'offline': return 'You are offline'
    case 'not_reachable': return `${other} is not reachable`
    case 'not_allowed':
    case 'needs_permission': return `${other} does not allow this`
    case 'busy': return `${other} is busy`
    case 'removed': return `${other} is not paired any more`
    case 'lost': return 'The connection was lost'
    case 'no_direct_path': return 'No direct connection'
    case 'other_is_older':
    case 'other_is_newer': return 'Punch has to be updated'
    case 'cannot_host': return 'Terminals cannot be turned on here'
    default: return session?.kind === 'use_port' ? 'This port is closed' : 'Something went wrong'
  }
}

export function duration(seconds: number): string {
  const all = Math.max(0, Math.floor(seconds))
  const minutes = Math.floor(all / 60)
  if (minutes >= 60) return `${Math.floor(minutes / 60)} h ${minutes % 60} min`
  return `${String(minutes).padStart(2, '0')}:${String(all % 60).padStart(2, '0')}`
}

export const time = (at: string | Date) =>
  new Date(at).toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit' })
export const date = (at: string | Date) =>
  new Date(at).toLocaleDateString('en-GB', { day: 'numeric', month: 'long', year: 'numeric' })

export function moment(at: string, now = new Date()): string {
  const then = new Date(at)
  const day = (it: Date) => new Date(it.getFullYear(), it.getMonth(), it.getDate()).getTime()
  const days = Math.round((day(now) - day(then)) / 86_400_000)
  if (days === 0) return `Today ${time(then)}`
  if (days === 1) return `Yesterday ${time(then)}`
  const year = then.getFullYear() === now.getFullYear() ? {} : ({ year: 'numeric' } as const)
  return `${then.toLocaleDateString('en-GB', { day: 'numeric', month: 'short', ...year })} ${time(then)}`
}
