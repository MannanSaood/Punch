// A pretended Rust for the pages of the desktop, only in tests. `install` runs in
// the page before anything else. It answers from `world` and remembers each call.
import type * as T from '../src/shared/types.ts'

export type World = {
  overview: T.Overview
  devices: T.Device[]
  online: string[]
  views: Record<string, T.View | T.Problem>
  messages: Record<string, T.Message[]>
  history: T.Past[]
  here: T.ThisDevice
  settings: T.Settings
  desktop: T.Desktop
  services: T.Service[]
  network: T.NetworkCheck
  watched: string
  sheet: T.Sheet
  sign: T.Sign
  /** Answers of commands that are not read from above. A `Problem` is thrown. */
  answers: Record<string, unknown>
}

export const file = (name: string, size = 2_400_000, more: Partial<T.FileInfo> = {}): T.FileInfo => ({
  name, size, risk: 'low', about: '', disguised: false, fingerprint: '', ...more,
})
const ago = (minutes: number) => new Date(Date.now() - minutes * 60_000).toISOString()
export const session = (change: Partial<T.Session>): T.Session => ({
  id: 's1', group: null, guest: null, words: [], kind: 'send', peer: null, state: { is: 'running' }, connection: null, files: [], progress: null, saved: [],
  port: null, streams: 0, traffic: 0, can_relay: false, unasked: false, paused: false, touches: false, types: false, end: null, since: ago(3), ended: null, ...change,
})
export const pixel = { id: 'd1', name: 'Pixel' }

export function world(): World {
  return {
    overview: { sessions: [], questions: [], picked: [], offered: null, online: true },
    devices: [
      { ...pixel, platform: 'android', paired_at: '2026-12-02T10:00:00Z', permissions: ['files', 'chat'], has_unlock: true, unattended_until: null, unasked_files: false, unasked_text: false, notified: false, called_itself: null },
      { id: 'd2', name: 'work-laptop', platform: 'linux', paired_at: '2026-11-20T10:00:00Z', permissions: ['files', 'clipboard', 'ports', 'chat', 'terminal'], has_unlock: false, unattended_until: null, unasked_files: false, unasked_text: false, notified: false, called_itself: null },
      { id: 'd3', name: 'Studio', platform: 'macos', paired_at: '2026-10-01T10:00:00Z', permissions: [], has_unlock: false, unattended_until: null, unasked_files: false, unasked_text: false, notified: false, called_itself: null },
    ],
    online: ['d1', 'd2'],
    views: {
      d1: { permissions: ['files', 'find'], ports: [], battery: { percent: 72, charging: false } },
      d2: { permissions: ['files', 'clipboard', 'terminal'], ports: [{ port: 5432, protocol: 'tcp', name: 'PostgreSQL' }], battery: null },
    },
    messages: {},
    history: [
      { kind: 'send', device: 'Pixel', guest: '', began: ago(65), ended: ago(60), outcome: 'done', connection: 'direct', files: [{ name: 'invoice.pdf', size: 2_400_000 }], port: null, traffic: 0, unattended: false },
      { kind: 'share_port', device: '', guest: '', began: ago(300), ended: ago(250), outcome: 'stopped', connection: 'relay', files: [], port: 3000, traffic: 48_300_000, unattended: false },
      { kind: 'receive', device: 'work-laptop', guest: '', began: ago(1500), ended: ago(1499), outcome: 'declined', connection: null, files: [{ name: 'setup.exe', size: 1 }, { name: 'b', size: 1 }], port: null, traffic: 0, unattended: false },
      { kind: 'hosted_terminal', device: 'work-laptop', guest: '', began: ago(3000), ended: ago(2900), outcome: 'done', connection: 'direct', files: [], port: null, traffic: 0, unattended: true },
    ],
    here: { name: 'Desk', hosting: true, can_host: true, can_paste: true, can_control: true, administrator: false, television: false, basic: false, idle_minutes: 10, max_minutes: 60 },
    settings: { server: 'wss://punch.example', relay: '', direct_only: false, chat_log: false, keep_history: true, warn_mobile_data: true, haptics: { animations: true, touchpad: true, scrolling: true, remote: true }, keep_running: true, look_for_updates: false, folder: null, clipboard_to: null, saved_ports: [], saved_in: 'C:\\Users\\Sam\\Downloads' },
    desktop: { tray: true, autostart: false, shortcut: 'works', clipboard_to: null, clipboard_shortcut: 'works', shares_copied: true, updates: 'off', newer: null },
    services: [
      { port: 3000, protocol: 'tcp', name: '', program: 'node.exe' },
      { port: 5432, protocol: 'tcp', name: 'PostgreSQL', program: 'postgres.exe' },
    ],
    network: {
      outlook: 'poor', advice: ['Turn on UPnP in the router, or forward one UDP port to this computer.'],
      found: { online: true, ipv4: true, ipv6: false, nat: 'hard', port_mapping: 'refused', vpn: true },
    },
    watched: 'sam@desk:~$ ls\r\nnotes.txt  photos\r\nsam@desk:~$ ',
    sheet: {
      id: 'q1', title: 'Pixel wants to send you invoice.pdf', lines: ['It is saved in Downloads.'], words: [], choices: [], details: [],
      warning: null, yes: 'Accept', no: 'Decline', careful: false,
    },
    sign: { controls: [{ name: 'work-laptop', since: ago(4) }], shortcut: 'works' },
    answers: {},
  }
}

export function install(all: World) {
  const heard = new Map<number, (it: unknown) => void>()
  let next = 1
  let channel = 0
  let index = 0
  const calls: [string, any][] = []
  const emit = (message: unknown) => heard.get(channel)!({ index: index++, message })
  const read: Record<string, (args: any) => unknown> = {
    listen: (args) => {
      channel = args.channel.id
      emit({ overview: all.overview })
    },
    devices: () => all.devices,
    online: () => all.online,
    look: ({ device }) => all.views[device],
    messages: ({ id }) => all.messages[id] ?? [],
    history: () => all.history,
    this_device: () => all.here,
    settings: () => all.settings,
    desktop: () => all.desktop,
    services: () => all.services,
    check_network: () => all.network,
    watched: () => all.watched,
    question: () => all.sheet,
    sign_read: () => all.sign,
    terminal_start: (args) => {
      setTimeout(() => heard.get(args.channel.id)!({ index: 0, message: { is: 'session', session: all.overview.sessions[0] } }), 20)
      return { id: 'd2', name: 'work-laptop' }
    },
    phone_start: ({ session, pictures }) => {
      const now = () => all.overview.sessions[0]
      const tell = [0, 0]
      setTimeout(() => heard.get(session.id)!({ index: tell[0]!++, message: now() }), 20)
      // For the tests, which make the pictures.
      Object.assign(window, { phoneShows: (it: ArrayBuffer) => heard.get(pictures.id)!({ index: tell[1]!++, message: it }) })
      return now()!.peer
    },
  }
  Object.assign(window, {
    calls,
    world: all,
    emit: (event: unknown) => emit({ event }),
    __TAURI_INTERNALS__: {
      transformCallback(callback: (it: unknown) => void) {
        heard.set(next, callback)
        return next++
      },
      unregisterCallback: (id: number) => heard.delete(id),
      async invoke(command: string, args: any) {
        if (!read[command] || command in all.answers) calls.push([command, args])
        const answer = command in all.answers ? all.answers[command] : read[command]?.(args)
        await new Promise((done) => setTimeout(done))
        if (answer && typeof answer === 'object' && 'code' in answer && 'message' in answer) throw answer
        // Rust sends text, so nothing is shared between the page and `world`.
        return answer === undefined ? null : JSON.parse(JSON.stringify(answer))
      },
    },
  })
}
