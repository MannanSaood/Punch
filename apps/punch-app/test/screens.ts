// Opens every page of the desktop app in a browser without a window, with a
// pretended Rust, and checks that it can be read and used: contrast, sizes,
// names of controls, a small window, 200 % text and the keyboard alone.
//
//   npm run build && node --experimental-strip-types test/screens.ts [--shots <folder>] [--only <part of a name>]
//
// It serves `dist` with the content security policy of the real app.
import assert from 'node:assert/strict'
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:http'
import type { AddressInfo } from 'node:net'
import { extname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { parseArgs } from 'node:util'
import type * as T from '../src/shared/types.ts'
import { Browser } from './browser.ts'
import { encoded, hears } from './drawn.ts'
import { helpers } from './in-page.ts'
import { file, install, pixel, session, world, type World } from './world.ts'

const { values: args } = parseArgs({ options: { shots: { type: 'string' }, only: { type: 'string', default: '' } } })
const at = (path: string) => fileURLToPath(new URL(path, import.meta.url))
if (args.shots) mkdirSync(args.shots, { recursive: true })

// ─── The pages, as the app serves them ───

const TYPES: Record<string, string> = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.woff2': 'font/woff2' }
const policy = Object.entries(JSON.parse(readFileSync(at('../src-tauri/tauri.conf.json'), 'utf8')).app.security.csp)
  .map(([name, value]) => `${name} ${value}`).join('; ')
const server = createServer((request, response) => {
  const path = new URL(request.url!, 'http://x').pathname
  if (path === '/favicon.ico') return void response.writeHead(204).end()
  try {
    const data = readFileSync(join(at('../dist'), path))
    response.writeHead(200, { 'content-type': TYPES[extname(path)] ?? 'text/plain', 'content-security-policy': policy }).end(data)
  } catch {
    response.writeHead(404).end()
  }
})
await new Promise<void>((done) => server.listen(0, '127.0.0.1', done))
const address = `http://127.0.0.1:${(server.address() as AddressInfo).port}`

// ─── The scenes ───

type Scene = { name: string; page?: string; set?: (all: World) => void; open?: string[] }
const invoice = file('invoice.pdf')
const trip = file('trip', 2_400_000_000, { folder: { files: 312, folders: 14, risky: ['tools/a.exe'], left_out: 2 }, risk: 'high' })
const [trick, long] = [file('photo\u202egpj.exe', 900, { risk: 'high', disguised: true }), file(`${'a very long name of a file '.repeat(8)}.tar.gz`, 5e9)]
const one = (change: Partial<T.Session>) => (all: World) => all.overview.sessions.push(session(change))
const over = (code: T.ProblemCode, message: string, change: Partial<T.Session> = {}) =>
  one({ files: [invoice], state: { is: 'failed', error: { code, message } }, ...change })
const show = (change: Partial<T.Session>) => (all: World) => {
  // Over sessions are not under "Active now", so the page is opened by starting it.
  all.answers.open_code = 's1'
  one(change)(all)
}
const together = (...all: Partial<T.Session>[]) => (world: World) =>
  world.overview.sessions.push(...all.map((it, index) => session({ id: `g${index}`, group: 'g', files: [invoice], peer: [pixel, laptop, { id: 'd3', name: 'Studio' }][index]!, ...it })))
const start = ['press("Receive")']
/** One code for several people. */
const crowd = (kind: 'collect' | 'hand_out', state: T.SessionState, ...all: Partial<T.Session>[]) => (world: World) => {
  world.answers.collect = 'g'
  const its = all.map((it, index) => session({ id: `p${index}`, group: 'g', kind: kind === 'collect' ? 'receive' : 'send', files: [invoice], guest: ['Ann', 'Bo with a very long name for a person', null][index]!, ...it }))
  world.overview.sessions.push(session({ id: 'g', group: 'g', kind, files: kind === 'collect' ? [] : [invoice], state }), ...its)
}
const joining = { guest: 'Studio', words: ['apple', 'river', 'stone', 'cloud'], files: [], state: { is: 'joining' } } as const
const typed = `(() => { const it = document.querySelector('.page input'); it.value = 'Ann'; it.dispatchEvent(new Event('input', { bubbles: true })) })()`
const codeOf = { is: 'code', code: '7421-K7M-Q2X' } as const
const laptop = { id: 'd2', name: 'work-laptop' }
const saved = (all: World) => {
  const port = { protocol: 'tcp' as const, local_port: 8096 }
  all.settings.saved_ports = [
    { ...port, id: '8096-d2', device: 'd2', port: 8096, name: 'Jellyfin' },
    { ...port, id: '22-gone', device: 'gone', port: 22, name: 'Old server' },
  ]
}
const photo: T.FileInfo = { ...invoice, name: 'sunset.jpg' }
const hosted = session({ id: 'h', kind: 'hosted_terminal', peer: { id: 'd2', name: 'work-laptop' }, connection: 'direct' })
const progress = { done: 960_000, total: 2_400_000 }
const web: T.Port = { port: 3000, protocol: 'tcp', name: 'Web', local_port: null }

const onPhone = (change: Partial<T.Session>) => one({ kind: 'phone', peer: pixel, connection: 'direct', ...change })
const films = `(async () => {
  for (const it of await (${encoded})(4)) phoneShows(it.buffer)
  for (let it = 0; it < 100; it += 1) {
    if (document.querySelector('main canvas')?.width === 360) return
    await new Promise((done) => setTimeout(done, 20))
  }
  throw Error('the picture never came')
})()`

// A drawn picture, because nobody can choose a window here.
const drawn = `navigator.mediaDevices.getDisplayMedia = async () => {
  const canvas = Object.assign(document.createElement('canvas'), { width: 320, height: 180 })
  canvas.getContext('2d').fillRect(0, 0, 9, 9)
  return canvas.captureStream(5)
}`
const waits = (text: string) => `new Promise((done, failed) => {
  const end = Date.now() + 8000
  const look = () => document.body.innerText.includes(${JSON.stringify(text)}) ? done() : Date.now() > end ? failed(Error('never said: ${text}')) : setTimeout(look, 50)
  look()
})`
const tvs = [{ id: 't1', name: 'Living room', model: 'Chromecast Ultra', through: null }, { id: 't2', name: 'Summer house', model: 'Google TV', through: 'work-laptop' }]
const onTv = (real: boolean, now: Partial<T.TvNow> = {}) => (all: World) => {
  Object.assign(all.answers, {
    tv_find: tvs, tv_connect: real, tv_start: { codec: 'vp8', sound: false, width: 320, height: 180, frames: 30 },
    tv_add: { wait: false, key: false, bits: 5e6, end: null, ...now },
  })
}

const scenes: Scene[] = [
  { name: 'home' },
  { name: 'home-first', set: (all) => { all.history = []; all.devices = [] } },
  { name: 'guide', set: (all) => { all.history = []; all.devices = [] }, open: ['press("See how it works")', 'press("Push the wall")'] },
  { name: 'home-offline', set: (all) => { all.overview.online = false } },
  { name: 'home-arrived', set: one({ kind: 'receive', files: [invoice], saved: ['invoice.pdf'], state: { is: 'done' } }) },
  { name: 'home-picked', set: (all) => { all.overview.picked = [{ id: 'f1', file: trick }] } },
  { name: 'home-newer', set: (all) => { all.desktop = { ...all.desktop, updates: 'works', newer: '0.11.0' } } },
  { name: 'home-dragging', open: ['emit({ type: "dragging", over: true })'] },
  { name: 'home-problem', open: ['emit({ type: "picked", files: [], problems: [{ code: "other", message: "a folder cannot be sent" }] })'] },
  { name: 'home-question', open: ['emit({ type: "question", question: { id: "q" } })'] },
  { name: 'home-wrong-code', set: (all) => { all.answers.open_code = { code: 'invalid_code', message: 'a code looks like 1234-ABC-DEF' } }, open: start },
  { name: 'send', set: (all) => { all.overview.picked = [{ id: 'f1', file: invoice }, { id: 'f2', file: trick }, { id: 'f3', file: long }] } },
  { name: 'send-several', set: (all) => { all.overview.picked = [{ id: 'f1', file: invoice }]; all.answers.send_to_all = 'g'; together({ state: { is: 'done' } }, { progress })(all) }, open: ['press("Pixel")', 'press("work-laptop")', 'press("Anyone with a code")', 'press("Anyone with a code")', 'press("Pixel")', 'press("work-laptop")', 'press("Send to 2")', waits('Sending to 2 devices'), `if (JSON.stringify(calls.filter((it) => it[0] === 'send_to_all').map((it) => it[1].devices)) !== '[["d1","d2"]]') throw Error(JSON.stringify(calls))`] },
  { name: 'several', set: together({ state: { is: 'done' } }, { progress }, { state: { is: 'asking' } }), open: ['press("Sending invoice.pdf to 3")'] },
  { name: 'several-over', set: together({ state: { is: 'done' } }, { state: { is: 'declined' } }, { progress }), open: ['press("Sending invoice.pdf to 3")', `emit({ type: 'session', session: { ...world.overview.sessions[2], state: { is: 'failed', error: { code: 'not_reachable', message: 'x' } } } })`, waits('Sent to 1 of 3 devices')] },
  { name: 'several-one', set: together({ progress }, { state: { is: 'asking' } }), open: ['press("Sending invoice.pdf to 2")', 'press("Pixel")', waits('Sending')] },
  { name: 'collect', set: crowd('collect', codeOf), open: ['press("From several people?")', waits('You say yes to each of them')] },
  { name: 'collect-some', set: crowd('collect', codeOf, { progress }, { state: { is: 'question', id: 'q' } }, { files: [], state: { is: 'joining' } }), open: ['press("Collecting files")', waits('Waiting for your yes')] },
  { name: 'collect-over', set: crowd('collect', codeOf, { state: { is: 'done' } }, { state: { is: 'declined' } }), open: ['press("Collecting files")', `emit({ type: 'session', session: { ...world.overview.sessions[0], state: { is: 'done' } } })`, waits('Files from 1 of 2 people')] },
  { name: 'collect-nobody', set: crowd('collect', codeOf), open: ['press("Collecting files")', `emit({ type: 'session', session: { ...world.overview.sessions[0], state: { is: 'stopped' } } })`, waits('Nobody came')] },
  { name: 'collect-one', set: crowd('collect', codeOf, { progress }), open: ['press("Collecting files")', 'press("Ann")', waits('Receiving')] },
  { name: 'hand-out', set: (all) => { all.overview.picked = [{ id: 'f1', file: invoice }]; all.answers.hand_out = 'g'; crowd('hand_out', codeOf)(all) }, open: ['press("For several people")', waits('Send to several people'), `if (JSON.stringify(calls.filter((it) => it[0] === 'hand_out').map((it) => it[1].files)) !== '[["f1"]]') throw Error(JSON.stringify(calls))`] },
  { name: 'hand-out-preparing', set: crowd('hand_out', { is: 'preparing' }), open: ['press("Files for several people")'] },
  { name: 'join-send', set: (all) => { all.answers.choose_files = [{ id: 'f1', file: invoice }]; show({ ...joining, files: [] })(all) }, open: [...start, 'press("Choose files")', waits('invoice.pdf'), typed, 'press("Send")', `if (JSON.stringify(calls.filter((it) => it[0] === 'join_group').map((it) => it[1])) !== '[{"id":"s1","name":"Ann","files":["f1"]}]') throw Error(JSON.stringify(calls))`] },
  { name: 'join-get', set: show({ ...joining, kind: 'receive', files: [] }), open: start },
  { name: 'join-asking', set: show({ ...joining, files: [invoice], state: { is: 'asking' } }), open: start },
  { name: 'send-folder', set: (all) => { all.overview.picked = [{ id: 'f1', file: trip }, { id: 'f2', file: invoice }] } },
  { name: 'receive-folder', set: show({ kind: 'receive', files: [trip], saved: ['trip'], state: { is: 'done' } }), open: start },
  { name: 'send-preparing', set: show({ files: [invoice], state: { is: 'preparing' } }), open: start },
  { name: 'send-code', set: show({ files: [invoice, trick], state: { is: 'code', code: '7421-K7M-Q2X' } }), open: start },
  { name: 'send-calling', set: show({ files: [invoice], peer: pixel, state: { is: 'calling' } }), open: start },
  { name: 'send-asking', set: show({ files: [invoice], peer: pixel, state: { is: 'asking' } }), open: start },
  { name: 'send-trying', set: show({ files: [long], peer: pixel, state: { is: 'trying' } }), open: start },
  { name: 'send-direct', set: show({ files: [invoice], peer: pixel, connection: 'direct', progress }), open: start },
  { name: 'send-relay', set: show({ files: [invoice, trick], connection: 'relay', progress }), open: start },
  { name: 'send-lost', set: show({ files: [invoice], progress, state: { is: 'lost', code: '7421-K7M-Q2X' } }), open: start },
  { name: 'send-done', set: show({ files: [invoice], peer: pixel, state: { is: 'done' } }), open: start },
  { name: 'send-declined', set: show({ files: [invoice], peer: pixel, state: { is: 'declined' } }), open: start },
  { name: 'send-stopped', set: show({ files: [invoice], state: { is: 'stopped' } }), open: start },
  { name: 'send-not-reachable', set: over('not_reachable', 'the device is not reachable', { id: 's1', peer: pixel }), open: ['go("s1")'] },
  { name: 'receive-question', set: show({ kind: 'receive', files: [invoice], state: { is: 'question', id: 'q' } }), open: start },
  { name: 'receive-done', set: show({ kind: 'receive', files: [trick], saved: [trick.name, 'b.txt'], state: { is: 'done' } }), open: start },
  { name: 'receive-nobody', set: show({ kind: 'open', state: { is: 'failed', error: { code: 'nobody_waiting', message: 'nobody is waiting on that code' } } }), open: start },
  { name: 'receive-no-direct', set: show({ kind: 'open', state: { is: 'failed', error: { code: 'no_direct_path', message: 'no direct connection was possible' } }, can_relay: true }), open: start },
  { name: 'devices', open: ['press("Devices")'] },
  { name: 'devices-none', set: (all) => { all.devices = [] }, open: ['press("Devices")'] },
  { name: 'device-phone', open: ['press("Devices")', 'press("Pixel")'] },
  { name: 'device-computer', open: ['press("Devices")', 'press("work-laptop")'] },
  // Each question is a connection, and the server refuses too many of them.
  {
    name: 'device-asked-once',
    set: (all) => { all.answers.look = all.views.d1 },
    open: [
      'press("Devices")', 'press("Pixel")', 'calls.length = 0',
      ...Array(6).fill('emit({ type: "devices" })'),
      'if (calls.some(([it]) => it === "look")) throw Error("a change of the list asks the device again")',
    ],
  },
  { name: 'device-unattended', set: (all) => { all.devices[1]!.unattended_until = new Date(Date.now() + 8e7).toISOString(); all.here.hosting = false }, open: ['press("Devices")', 'press("work-laptop")'] },
  { name: 'device-unasked', set: (all) => { all.devices[0]!.unasked_files = true }, open: ['press("Devices")', 'press("Pixel")', 'press("More about this device")'] },
  { name: 'receive-unasked', set: show({ kind: 'receive', files: [photo], saved: ['sunset.jpg'], peer: pixel, unasked: true, state: { is: 'done' } }), open: start },
  { name: 'home-unasked', set: one({ kind: 'receive', files: [photo], saved: ['sunset.jpg'], peer: pixel, unasked: true, state: { is: 'done' } }) },
  { name: 'home-many-unasked', set: (all) => { all.overview.sessions = [1, 2, 3, 4].map((it) => session({ id: `u${it}`, kind: 'receive', files: [photo], saved: ['sunset.jpg'], peer: pixel, unasked: true, state: { is: it === 4 ? 'stopped' : 'done' } })) } },
  { name: 'device-naming', set: (all) => { all.devices[0]!.called_itself = 'SM-S931B' }, open: ['press("Devices")', 'press("Pixel")', 'press("Change the name")'] },
  { name: 'device-away', open: ['press("Devices")', 'press("Studio")'] },
  { name: 'device-clipboard', set: (all) => { all.devices[1]!.unasked_text = true }, open: ['press("Devices")', 'press("work-laptop")'] },
  { name: 'device-clipboard-linux', set: (all) => { all.desktop.shares_copied = false }, open: ['press("Devices")', 'press("Pixel")'] },
  { name: 'device-shortcut', set: (all) => { all.desktop.clipboard_to = 'd1'; all.desktop.clipboard_shortcut = 'taken' }, open: ['press("Devices")', 'press("Pixel")', 'press("More about this device")'] },
  { name: 'clipboard-sent', set: show({ kind: 'send_clipboard', peer: pixel, connection: 'direct', state: { is: 'done' } }), open: start },
  { name: 'clipboard-asking', set: show({ kind: 'send_clipboard', peer: pixel, state: { is: 'asking' } }), open: start },
  { name: 'clipboard-received', set: show({ kind: 'receive_clipboard', peer: pixel, state: { is: 'done' } }), open: start },
  { name: 'pair', open: ['press("Devices")', 'press("Pair a device")'] },
  { name: 'pair-code', set: show({ kind: 'pair', state: { is: 'code', code: '7421-K7M-Q2X' } }), open: start },
  { name: 'pair-question', set: show({ kind: 'pair', state: { is: 'question', id: 'q' } }), open: start },
  { name: 'pair-done', set: show({ kind: 'pair', peer: pixel, state: { is: 'done' } }), open: start },
  { name: 'pair-declined', set: show({ kind: 'pair', state: { is: 'declined' } }), open: start },
  { name: 'ports', open: ['press("Ports")'] },
  { name: 'ports-saved', set: saved, open: ['press("Ports")'] },
  { name: 'ports-none', set: (all) => { all.services = []; all.devices = [] }, open: ['press("Ports")', 'press("Share this port")'] },
  { name: 'ports-not-allowed', set: (all) => { all.answers.share_port = { code: 'needs_permission', message: 'x' } }, open: ['press("Ports")', 'press("node.exe")', 'press("Pixel")', 'press("Share this port")'] },
  { name: 'port-shared', set: show({ kind: 'share_port', port: web, peer: pixel, streams: 2, traffic: 48_300_000 }), open: start },
  { name: 'port-used', set: show({ kind: 'use_port', port: { ...web, local_port: 3001 }, peer: pixel, connection: 'direct', traffic: 1_200_000 }), open: [...start, 'press("Open it often?")'] },
  { name: 'port-is-saved', set: (all) => { saved(all); show({ kind: 'use_port', port: { ...web, port: 8096, local_port: 3001 }, peer: laptop, connection: 'direct' })(all) }, open: start },
  {
    name: 'terminal-asked-once',
    set: (all) => { all.online = ['d2']; all.answers.look = all.views.d2 },
    open: [
      'press("Terminal")', 'calls.length = 0',
      'for (let it = 0; it < 6; it += 1) dispatchEvent(new Event("focus"))',
      '(() => { const all = calls.filter(([it]) => it === "look").length; if (all !== 2) throw Error(`one after the other, and not ${all} times`) })()',
    ],
  },
  { name: 'terminal', open: ['press("Terminal")'] },
  { name: 'watch', set: one(hosted), open: ['press("Watch")'] },
  { name: 'watch-taken', set: (all) => { one(hosted)(all); all.desktop.shortcut = 'taken' } },
  { name: 'chat', set: (all) => { one({ id: 'c', kind: 'chat', peer: pixel, connection: 'direct' })(all); all.messages.c = [{ mine: true, text: 'Hello <b>you</b>', time: hosted.since }, { mine: false, text: 'w'.repeat(300), time: hosted.since }] }, open: ['press("Chat")'] },
  { name: 'chat-none', open: ['press("Chat")'] },
  { name: 'chat-code', set: show({ kind: 'chat', state: { is: 'code', code: '7421-K7M-Q2X' } }), open: start },
  { name: 'history', open: ['press("History")'] },
  { name: 'history-none', set: (all) => { all.history = [] }, open: ['press("History")'] },
  { name: 'settings', open: ['press("Settings")'] },
  { name: 'settings-updates', set: (all) => { all.desktop.updates = 'works'; all.answers.update = { is: 'newest' } }, open: ['press("Settings")', 'press("Look for updates")', 'document.body.innerText.includes("This is the newest Punch.") || (() => { throw Error("it does not say what it found") })()'] },
  { name: 'settings-limits', set: (all) => { all.desktop = { ...all.desktop, tray: false, autostart: true, shortcut: 'taken', updates: 'works', newer: '0.11.0' }; all.settings.look_for_updates = true; all.here.can_host = all.here.hosting = false }, open: ['press("Settings")'] },
  { name: 'network', open: ['press("Settings")', 'press("Check this network")'] },
  { name: 'active', set: (all) => { for (const it of [{ files: [invoice], progress, peer: pixel }, { kind: 'share_port', port: web }, { files: [long], state: { is: 'code', code: '7421-K7M-Q2X' } }] as Partial<T.Session>[]) one({ ...it, id: String(all.overview.sessions.length) })(all) } },
  { name: 'question', page: 'question' },
  { name: 'question-terminal', page: 'question', set: (all) => { all.sheet = { ...all.sheet, title: 'work-laptop wants to control this computer', warning: 'Full access. This account can become Administrator, so the device could control everything on this computer.', lines: ['It ends after 10 minutes without use, or 60 minutes in total. You can stop it at any time.'], yes: 'Allow this session', careful: true } } },
  { name: 'question-words', page: 'question', set: (all) => { all.sheet = { ...all.sheet, title: 'Compare these words', words: ['anchor', 'violet', 'harbor', 'copper'], lines: ['Both devices must show the same words in the same order.'], yes: 'They are the same', no: 'They are different', careful: true } } },
  { name: 'question-choices', page: 'question', set: (all) => { all.sheet = { ...all.sheet, title: `What may ${'M'.repeat(60)} do here?`, choices: [{ text: 'Files', detail: 'You accept each time.', chosen: true, careful: false }, { text: 'Terminal', detail: 'Full access to your account.\nYou are asked every time.', chosen: false, careful: true }], yes: 'Allow' } } },
  { name: 'question-folder', page: 'question', set: (all) => { all.sheet = { ...all.sheet, title: 'Pixel sends you a folder', lines: [], choices: [{ text: 'trip', detail: 'Folder with 312 files, 2.4 GB\nHigh risk. Has programs or scripts in it. They can run code on your system.\nThe riskiest:\ntools/a.exe\nfilms.zip', chosen: true, careful: true }], warning: 'High risk. Accept only if you know the sender and expected this.', details: ['Saved in: C:\\Users\\Sam\\Downloads', 'Fingerprint: 3f9a-77c1-0b2e'] } } },
  { name: 'question-clipboard', page: 'question', set: (all) => { all.sheet = { ...all.sheet, title: 'Pixel sends you text to paste', lines: ['3 lines, 212 bytes. It replaces what is on your clipboard.', 'Paste it only where you expect it. A terminal can run each line as a command.'], yes: 'Put on clipboard' } } },
  { name: 'question-file', page: 'question', set: (all) => { all.sheet = { ...all.sheet, title: 'Pixel sends you a file', lines: [], choices: [{ text: 'invoice.pdf', detail: '2.4 MB\nNo known risk. Open it only if you expected it.', chosen: true, careful: false }], details: ['Saved in: C:\\Users\\Sam\\Downloads', 'Fingerprint: 3f9a-77c1-0b2e', 'Closing this, or not answering in time, means no.'] } } },
  { name: 'question-risk', page: 'question', set: (all) => { all.sheet = { ...all.sheet, title: 'The person who gave you this code sends you 2 files', lines: [], warning: 'High risk. Accept only if you know the sender and expected this.', careful: true, choices: [{ text: 'invoice\ufffdfdp.exe', detail: '2.4 MB\nThe name has hidden characters, shown as \ufffd\nHigh risk. A program or script. It can run code on your system.', chosen: true, careful: true }, { text: 'photo.jpg', detail: '2.4 MB\nNo known risk. Open it only if you expected it.', chosen: true, careful: false }], details: ['Saved in: C:\\Users\\Sam\\Downloads', 'invoice\ufffdfdp.exe\n3f9a 77c1 0b2e d418'] } }, open: ['document.querySelector("summary").click()'] },
  { name: 'question-gone', page: 'question', set: (all) => { all.answers.question = { code: 'too_late', message: 'this question is over' } } },
  { name: 'tv', page: 'tv', set: onTv(true) },
  { name: 'tv-many', page: 'tv', set: (all) => { all.answers.tv_find = [...tvs, ...Array.from({ length: 7 }, (_, it) => ({ id: `m${it}`, name: it ? `Room ${it}` : 'W'.repeat(60), model: 'Chromecast', through: null }))] } },
  { name: 'tv-looking', page: 'tv', set: (all) => { all.answers.tv_find = [] } },
  { name: 'tv-none', page: 'tv', set: (all) => { all.answers.tv_find = [] }, open: [waits('No TV found yet')] },
  { name: 'tv-unsure', page: 'tv', set: onTv(false), open: [drawn, 'press("Living room")', waits('Is this really your TV?')] },
  { name: 'tv-unsure-far', page: 'tv', set: onTv(false), open: [drawn, 'press("Summer house")', waits('Somebody in its network')] },
  { name: 'tv-shows', page: 'tv', set: onTv(true), open: [drawn, 'press("Living room")', waits('Shows your screen')] },
  { name: 'tv-ended', page: 'tv', set: onTv(true, { end: 'there' }), open: [drawn, 'press("Living room")', waits('It was ended at the TV.')] },
  { name: 'tv-refused', page: 'tv', set: (all) => { onTv(true)(all); all.answers.tv_start = { code: 'not_reachable', message: 'the TV did not start' } }, open: [drawn, 'press("Living room")', waits('did not start')] },
  { name: 'device-screen', set: (all) => { const it = all.views.d1 as T.View; it.permissions.push('phone') }, open: ['press("Devices")', 'press("Pixel")'] },
  { name: 'phone', page: 'phone', set: onPhone({ touches: true, types: true }), open: [films] },
  { name: 'phone-old', page: 'phone', set: onPhone({ touches: true }), open: [films, `(() => { const it = document.querySelector('textarea'); it.value = 'hi'; it.dispatchEvent(new InputEvent('input', { bubbles: true })) })()`, waits('Typing needs Android 13')] },
  { name: 'phone-seen', page: 'phone', set: onPhone({}), open: [films] },
  { name: 'phone-question', page: 'phone', set: onPhone({ touches: true, paused: true }), open: [films] },
  { name: 'phone-asks', page: 'phone', set: onPhone({ state: { is: 'asking' } }) },
  { name: 'phone-declined', page: 'phone', set: onPhone({ state: { is: 'declined' } }) },
  { name: 'phone-away', page: 'phone', set: (all) => { all.answers.phone_start = { code: 'not_reachable', message: 'this device is not reachable' } } },
  { name: 'sign', page: 'sign' },
  { name: 'sign-taken', page: 'sign', set: (all) => { all.sign.shortcut = 'taken'; all.sign.controls.push({ name: 'x'.repeat(64), since: hosted.since }) } },
]

const SIZES: Record<string, [width: number, height: number, text: number][]> = {
  index: [[1120, 740, 100], [480, 400, 100], [1920, 1040, 100], [1120, 740, 200], [480, 400, 200]],
  question: [[560, 640, 100], [400, 360, 100], [560, 640, 200], [400, 360, 200]],
  sign: [[400, 150, 100], [400, 150, 200]],
  phone: [[400, 860, 100], [280, 400, 100], [400, 860, 200], [280, 400, 200]],
  tv: [[560, 620, 100], [400, 420, 100], [560, 620, 200], [400, 420, 200]],
}

async function enter(browser: Browser, scene: Scene, text = 100) {
  const all = world()
  scene.set?.(all)
  // Tauri freezes it too (`freezePrototype`), and not every package expects that.
  const script = `Object.freeze(Object.prototype);(${install})(${JSON.stringify(all)});(${helpers})();localStorage.setItem('punch-text-size', ${text});localStorage.removeItem('punch-guide');
    window.go = (id) => { const it = world.overview.sessions.find((one) => one.id === id); emit({ type: 'session', session: { ...it, state: { is: 'calling' } } }); return new Promise((done) => setTimeout(() => { press('Sending'); emit({ type: 'session', session: it }); done() }, 50)) }`
  await browser.open(`${address}/${scene.page ?? 'index'}.html`, script)
  await browser.until(scene.page ? 'document.querySelector("h1, [role=alert], [role=status]")' : 'document.getElementById("title") && window.world')
  await settle(browser)
  for (const step of scene.open ?? []) {
    await browser.run(step)
    await settle(browser)
  }
  // The terminal draws only while it is in sight, and its code arrives later.
  if (scene.name === 'watch')
    await browser.until('document.querySelector(".xterm")?.scrollIntoView() || document.querySelector(".xterm-rows")?.textContent.trim()')
}
/** Two frames and the timers in between. */
const settle = (browser: Browser) =>
  browser.run('document.fonts.ready.then(() => new Promise((done) => setTimeout(() => requestAnimationFrame(() => setTimeout(done, 10)), 10)))')

let failures = 0
let checks = 0
function fail(text: string) {
  failures += 1
  console.log(`x ${text}`)
}

async function look(browser: Browser, scene: Scene) {
  const sizes = SIZES[scene.page ?? 'index']!
  for (const [index, [width, height, text]] of sizes.entries()) {
    const where = `${scene.name} ${width}x${height} ${text}%`
    try {
      await browser.size(width, height)
      await browser.still(true)
      await enter(browser, scene, text)
      const alone = scene.name === 'question-gone'
      const wrong: string[] = (await browser.run(`check(${JSON.stringify(scene.page ?? 'index')})`))
        .filter((it: string) => !(alone && it === '0 titles'))
      // The order is the same in every size. The first and the hardest are enough.
      if (index === 0 || index === sizes.length - 1) wrong.push(...(await walk(browser)))
      wrong.push(...browser.problems)
      checks += 1
      for (const it of new Set(wrong)) fail(`${where}: ${it}`)
    } catch (error) {
      fail(`${where}: ${error}`)
    }
    if (!args.shots) continue
    const picture = await browser.picture().catch(() => undefined)
    if (picture) writeFileSync(join(args.shots, `${scene.name}-${width}-${text}.png`), picture)
  }
}

/** Presses Tab until it starts again. Everything has to be reached and seen. */
async function walk(browser: Browser): Promise<string[]> {
  const wrong: string[] = []
  await browser.run(`(() => {
    const groups = new Set()
    window.left = new Set([...document.querySelectorAll('button, input, select')].filter((it) => {
      if (it.disabled || !it.checkVisibility() || it.closest('.xterm')) return false
      if (it.type !== 'radio') return true
      const first = !groups.has(it.name)
      groups.add(it.name)
      return first
    }).map((it) => it.type === 'radio' ? it.name : it))
    window.all = left.size
  })()`)
  const all = await browser.run('all')
  for (let index = 0; index < all + 12; index += 1) {
    await browser.key('Tab')
    const said = await browser.run(`(() => {
      const it = document.activeElement
      if (it === document.body || it.closest('.xterm')) return ''
      left.delete(it.type === 'radio' ? it.name : it)
      const near = it.closest('label.row, label.tile, .choice') ?? it
      const box = near.getBoundingClientRect()
      const seen = box.bottom > 0 && box.top < innerHeight && box.right > 0 && box.left < innerWidth
      const style = getComputedStyle(near)
      return (seen ? '' : 'focus out of sight: ' + nameOf(it)) || (style.outlineStyle === 'none' || !parseFloat(style.outlineWidth) ? 'focus cannot be seen: ' + nameOf(it) : '')
    })()`)
    if (said) wrong.push(said)
    if (!(await browser.run('left.size'))) break
  }
  const missed = await browser.run('[...left].map((it) => typeof it === "string" ? it : nameOf(it))')
  if (missed.length) wrong.push(`not reached with Tab: ${missed.join(', ')}`)
  return wrong
}

// ─── Whole tasks, with the keyboard only ───

type Task = [name: string, set: (all: World) => void, work: (browser: Browser) => Promise<void>, page?: string]
const calls = (browser: Browser): Promise<[string, any][]> => browser.run('calls')
const focus = (browser: Browser) => browser.run('nameOf(document.activeElement)')
async function tabTo(browser: Browser, name: string) {
  for (let index = 0; index < 60; index += 1) {
    if ((await focus(browser)).startsWith(name)) return
    await browser.key('Tab')
  }
  throw new Error(`Tab never reached ${name}`)
}
const title = (text: string) => `document.getElementById('title')?.textContent.trim().startsWith(${JSON.stringify(text)})`

const tasks: Task[] = [
  ['send to a device', (all) => { all.answers.choose_files = [{ id: 'f1', file: invoice }]; all.answers.send = 's9' }, async (browser) => {
    await browser.key('Ctrl+o')
    await browser.until(title('Send files'))
    await tabTo(browser, 'Pixel')
    await browser.key(' ')
    await tabTo(browser, 'Send')
    assert.equal(await focus(browser), 'Send')
    await browser.key('Enter')
    await browser.until('calls.some(([it]) => it === "send")')
    const sent = (await calls(browser)).find(([it]) => it === 'send')
    assert.deepEqual(sent![1], { files: ['f1'], to: { with: 'device', id: 'd1' }, copies: 1 })
    await browser.run(`emit({ type: 'session', session: ${JSON.stringify(session({ id: 's9', files: [invoice], peer: pixel, state: { is: 'calling' } }))} })`)
    await browser.until(title('Looking for Pixel'))
    await browser.run(`emit({ type: 'session', session: ${JSON.stringify(session({ id: 's9', files: [invoice], peer: pixel, state: { is: 'done' } }))} })`)
    await browser.until(title('Sent'))
    assert.notEqual(await browser.run('document.activeElement.tagName'), 'BODY')
  }],
  ['send a whole folder', (all) => { all.answers.choose_files = [{ id: 'f1', file: invoice }]; all.answers.choose_whole_folder = [{ id: 'f2', file: trip }]; all.answers.send = 's9' }, async (browser) => {
    await browser.key('Ctrl+o')
    await browser.until(title('Send files'))
    await tabTo(browser, 'A whole folder')
    await browser.key('Enter')
    await browser.until('document.body.innerText.includes("312 files, 2 links not sent")')
    await tabTo(browser, 'Make a code')
    await browser.key('Enter')
    await browser.until('calls.some(([it]) => it === "send")')
    assert.deepEqual((await calls(browser)).find(([it]) => it === 'send')![1], { files: ['f1', 'f2'], to: { with: 'code' }, copies: 1 })
  }],
  ['a computer without paired devices is not called offline', (all) => { all.overview.online = false; all.devices = [] }, async (browser) => {
    const said = 'document.body.innerText.includes("You are offline")'
    await browser.until('document.querySelector(".one")')
    assert.equal(await browser.run(said), false)
    await browser.run('dispatchEvent(new Event("offline"))')
    await browser.until(said)
  }],
  ['the clipboard goes to a device, and the shortcut for it is turned on', (all) => { all.answers.send_clipboard = 's1'; one({ kind: 'send_clipboard', peer: pixel, state: { is: 'asking' } })(all) }, async (browser) => {
    await browser.key('Ctrl+2')
    await tabTo(browser, 'Pixel')
    await browser.key('Enter')
    await browser.until(title('Pixel'))
    await browser.run('press("More about this device")')
    await browser.run('press("Send my clipboard here")')
    await browser.until('calls.some(([it]) => it === "set_clipboard_key")')
    await browser.run('press("Send clipboard")')
    await browser.until(title('Waiting for Pixel'))
    const said = (await calls(browser)).filter(([it]) => it.includes('clipboard'))
    assert.deepEqual(said, [['set_clipboard_key', { device: 'd1' }], ['send_clipboard', { device: 'd1' }]])
  }],
  ['a saved port is opened, forgotten and saved', (all) => { saved(all); all.answers.open_saved = 's1'; one({ kind: 'use_port', port: { ...web, local_port: 3001 }, peer: pixel, connection: 'direct' })(all) }, async (browser) => {
    await browser.key('Ctrl+3')
    await tabTo(browser, 'Open Jellyfin')
    await browser.key('Enter')
    await browser.until('calls.some(([it]) => it === "open_saved")')
    await browser.until('document.body.innerText.includes("localhost:3001")')
    await browser.run('press("Open it often?")')
    await browser.run('document.getElementById("keep").focus()')
    await browser.type('My site')
    await browser.key('Enter')
    await browser.until('calls.some(([it]) => it === "save_port")')
    await browser.key('Ctrl+3')
    await tabTo(browser, 'Forget Jellyfin')
    await browser.key('Enter')
    await browser.until('calls.some(([it]) => it === "forget_port")')
    const said = (await calls(browser)).filter(([it]) => it.endsWith('_port') || it === 'open_saved')
    assert.deepEqual(said, [['open_saved', { id: '8096-d2' }], ['save_port', { id: 's1', name: 'My site' }], ['forget_port', { id: '8096-d2' }]])
  }],
  ['the relay is used once, after a question', (all) => { all.answers.relay_once = 's2'; show({ kind: 'open', state: { is: 'failed', error: { code: 'no_direct_path', message: 'x' } }, can_relay: true })(all) }, async (browser) => {
    await browser.run('press("Receive")')
    await browser.until('document.body.innerText.includes("Use the relay once")')
    await browser.run('press("Use the relay once")')
    await browser.until('calls.some(([it]) => it === "relay_once")')
    assert.deepEqual((await calls(browser)).find(([it]) => it === 'relay_once')![1], { id: 's1' })
  }],
  ['a terminal uses the relay once, in a page of its own', () => {}, async (browser) => {
    const set = (all: World) => {
      all.answers.terminal_relay = 'terminal.html?next'
      show({ kind: 'terminal', peer: laptop, state: { is: 'failed', error: { code: 'no_direct_path', message: 'no direct way' } }, can_relay: true })(all)
    }
    await enter(browser, { name: 'terminal-relay', page: 'terminal', set })
    await browser.until('document.body.innerText.includes("no direct way")')
    await browser.run('press("Use the relay once")')
    await browser.until('location.search === "?next" && document.body.innerText.includes("work-laptop")')
  }],
  ['receive with a code', (all) => { all.answers.open_code = 's1' }, async (browser) => {
    await browser.key('Ctrl+3')
    await browser.until(title('Share a port'))
    await browser.key('Ctrl+e')
    await browser.until('document.activeElement.id === "code"')
    await browser.type('7421-K7M-Q2X')
    await browser.key('Enter')
    await browser.until('calls.some(([it]) => it === "open_code")')
    assert.deepEqual((await calls(browser))[0], ['open_code', { code: '7421-K7M-Q2X' }])
  }],
  ['a code can be entered where the port or the chat is expected', (all) => { all.answers.open_code = { code: 'invalid_code', message: 'a code looks like 1234-ABC-DEF' } }, async (browser) => {
    for (const [page, name] of [['Ports', 'Share a port'], ['Chat', 'Chat']]) {
      await browser.run(`press("${page}")`)
      await browser.until(title(name!))
      await browser.run('document.querySelector("#code").focus()')
      await browser.type('7421-K7M-Q2X')
      await browser.key('Enter')
      await browser.until('document.querySelector("#code-note[role=alert]")')
      await browser.key('Escape')
      await browser.until('document.querySelector(".two")')
    }
    assert.equal((await calls(browser)).filter(([it]) => it === 'open_code').length, 2)
  }],
  ['the shapes at home can be turned, and only a click opens something', (all) => { all.answers.choose_files = [] }, async (browser) => {
    const mouse = (type: string, x: number, y: number) =>
      browser.call('Input.dispatchMouseEvent', { type, x, y, button: 'left', buttons: type === 'mouseReleased' ? 0 : 1, clickCount: 1 })
    const box = await browser.run('(() => { const it = document.querySelector(".one").getBoundingClientRect(); return { x: it.x + it.width / 2, y: it.y + it.height / 2, far: it.width * 0.4 } })()')
    const turn = () => browser.run('document.querySelector(".one path").getAttribute("transform")')
    await mouse('mousePressed', box.x + box.far, box.y)
    const before = await turn()
    for (let step = 1; step <= 10; step += 1) await mouse('mouseMoved', box.x + Math.cos(step * 0.15) * box.far, box.y + Math.sin(step * 0.15) * box.far)
    await mouse('mouseReleased', box.x + Math.cos(1.5) * box.far, box.y + Math.sin(1.5) * box.far)
    assert.notEqual(await turn(), before)
    assert(!(await calls(browser)).some(([it]) => it === 'choose_files'))
    await browser.run('new Promise((done) => setTimeout(done, 60))')
    await mouse('mousePressed', box.x, box.y)
    await mouse('mouseReleased', box.x, box.y)
    await browser.until('calls.some(([it]) => it === "choose_files")')
  }],
  ['files leave in drops', (all) => { all.answers.open_code = 's1'; one({ files: [invoice], peer: pixel, connection: 'direct', progress: { done: 0, total: 2_400_000 } })(all) }, async (browser) => {
    await browser.run('press("Receive")')
    const at = '+document.querySelector("[role=progressbar]").ariaValueNow'
    for (const part of [0.2, 0.45, 0.6]) {
      await browser.run(`emit({ type: 'session', session: { ...world.overview.sessions[0], progress: { done: ${part * 2_400_000}, total: 2400000 } } })`)
      await browser.until(`${at} === ${Math.floor(part * 100)}`)
    }
    // More than the shape itself: a drop is on its way.
    await browser.until('(document.querySelector(".sheet-of-drops path").getAttribute("d").match(/M/g) ?? []).length > 1')
  }],
  ['a wrong code keeps the focus in the field', (all) => { all.answers.open_code = { code: 'invalid_code', message: 'a code looks like 1234-ABC-DEF' } }, async (browser) => {
    await browser.key('Ctrl+e')
    await browser.until('document.activeElement.id === "code"')
    await browser.type('12')
    await browser.key('Enter')
    await browser.until('document.querySelector("#code-note[role=alert]")?.textContent.includes("A code looks like")')
    assert.equal(await browser.run('document.activeElement.id + document.activeElement.getAttribute("aria-invalid")'), 'codetrue')
  }],
  ['turning a permission on asks, turning it off does not', () => {}, async (browser) => {
    await browser.key('Ctrl+2')
    await tabTo(browser, 'Pixel')
    await browser.key('Enter')
    await browser.until(title('Pixel'))
    await tabTo(browser, 'Open ports')
    await browser.key(' ')
    await browser.until('calls.some(([it]) => it === "ask_permissions")')
    assert.equal(await browser.run('document.activeElement.getAttribute("aria-checked")'), 'false')
    await browser.run('press("Start a chat")')
    await browser.until('calls.some(([it]) => it === "deny")')
    const said = (await calls(browser)).filter(([it]) => it !== 'look')
    assert.deepEqual(said, [['ask_permissions', { device: 'd1', wanted: ['ports'] }], ['deny', { device: 'd1', permission: 'chat' }]])
    await browser.key('Escape')
    await browser.until(title('Devices'))
  }],
  ['stop whoever controls this computer', one(hosted), async (browser) => {
    await browser.until('document.querySelector(".host")')
    await tabTo(browser, 'Stop the control')
    await browser.key('Enter')
    await browser.until('calls.some(([it]) => it === "stop")')
    await browser.run('emit({ type: "session", session: { ...world.overview.sessions[0], state: { is: "stopped" }, ended: new Date().toISOString() } })')
    await browser.until('!document.querySelector(".host")')
    assert.match(await browser.run('document.querySelector(".toast").textContent'), /work-laptop no longer controls/)
    assert.notEqual(await browser.run('document.activeElement.tagName'), 'BODY')
  }],
  ['the first message of a chat is there', one({ id: 'c', kind: 'chat', peer: pixel }), async (browser) => {
    await browser.key('Ctrl+5')
    await browser.until(title('Chat'))
    for (const text of ['first', 'second'])
      await browser.run(`emit({ type: 'message', session: 'c', message: { mine: false, text: '${text}', time: new Date().toISOString() } })`)
    await browser.until('document.querySelectorAll(".messages li").length === 2')
    assert.match(await browser.run('document.querySelector(".messages").textContent'), /first.*second/)
  }],
  ['F6 goes around the parts', one({ files: [invoice], progress }), async (browser) => {
    const seen = new Set<string>()
    for (let index = 0; index < 3; index += 1) {
      await browser.key('F6')
      seen.add(await browser.run('document.activeElement.closest("[data-part]").className.split(" ")[0]'))
    }
    assert.deepEqual([...seen].sort(), ['active', 'nav', 'page'])
  }],
  ['the guide can be done with the keyboard, and is offered once', (all) => { all.history = []; all.devices = [] }, async (browser) => {
    await tabTo(browser, 'See how it works')
    await browser.key('Enter')
    await browser.until(title('How it works'))
    for (const act of ['Push the wall', 'Type the code', 'Knock together', 'Let it in', 'Bring them together']) {
      await tabTo(browser, act)
      await browser.key('Enter')
      const on = act === 'Bring them together' ? 'Finished' : 'Continue'
      await browser.until(`[...document.querySelectorAll('button')].some((it) => it.textContent === '${on}')`)
      await tabTo(browser, on)
      await browser.key('Enter')
    }
    await browser.until(title('Home'))
    assert(!(await browser.run('document.body.innerText')).includes('See how it works'))
    assert.deepEqual((await calls(browser)).filter(([it]) => it !== 'look'), [])
  }],
  ['the mouse and the keyboard are used on a phone', onPhone({ touches: true, types: true }), async (browser) => {
    await browser.run(films)
    await settle(browser)
    const box = await browser.run('(() => { const it = document.querySelector("canvas").getBoundingClientRect(); return { x: it.x, y: it.y, width: it.width, height: it.height } })()')
    assert(Math.abs(box.width / box.height - 360 / 800) < 0.01, 'it has the shape of the phone')
    const color = (y: number) => browser.run(`[...document.querySelector('canvas').getContext('2d').getImageData(180, ${y}, 1, 1).data].map((it) => it > 120)`)
    assert.deepEqual([await color(200), await color(600)], [[true, false, false, true], [false, false, true, true]])
    const mouse = (type: string, x: number, y: number, button = 'left') =>
      browser.call('Input.dispatchMouseEvent', { type, x: box.x + box.width * x, y: box.y + box.height * y, button, buttons: type === 'mouseReleased' ? 0 : button === 'left' ? 1 : 2, clickCount: 1 })
    await mouse('mousePressed', 0.5, 0.5)
    await mouse('mouseMoved', 0.5, 0.25)
    await mouse('mouseReleased', 0.5, 0.25)
    await browser.type('hi')
    await browser.key('Enter')
    await mouse('mousePressed', 0.5, 0.5, 'right')
    await mouse('mouseReleased', 0.5, 0.5, 'right')
    await browser.run('press("Home")')
    await browser.until(`calls.filter(([it]) => it === "phone_act").length >= 7`).catch(async (error) => { throw Error(`${error}: ${JSON.stringify((await calls(browser)).slice(4))}`) })
    const said = (await calls(browser)).filter(([it]) => it === 'phone_act').map(([, { input }]) => input)
    const near = (it: number, part: number) => assert(Math.abs(it / 65535 - part) < 0.01, `${it} is not ${part}`)
    const [down, move, up] = said
    for (const [it, phase, y] of [[down, 'down', 0.5], [move, 'move', 0.25], [up, 'up', 0.25]] as const) {
      assert.equal(it.phase, phase)
      near(it.x, 0.5)
      near(it.y, y)
    }
    assert.deepEqual(said.slice(3), [
      { do: 'type', text: 'hi' }, { do: 'key', key: 'enter' }, { do: 'key', key: 'back' }, { do: 'key', key: 'home' },
    ])
    // Each picture was answered, or the phone would wait.
    assert.equal((await calls(browser)).filter(([it]) => it === 'phone_seen').length, 4)
    // This browser plays nothing before the first click, so the sound comes now.
    await browser.run(`${hears}; 0`)
    for (let it = 0; it < 20 && !(await browser.run('heard.length')); it += 1) {
      await browser.run(films)
      await browser.run('new Promise((done) => setTimeout(done, 100))')
    }
    await browser.until('heard.some((it) => it > 0.005 && it < 0.02)')
  }, 'phone'],
  ['larger text is kept', () => {}, async (browser) => {
    await browser.key('Ctrl++')
    assert.equal(await browser.run('document.documentElement.style.fontSize + localStorage.getItem("punch-text-size")'), '125%125')
    await browser.key('Ctrl+0')
    assert.equal(await browser.run('document.documentElement.style.fontSize'), '100%')
  }],
  ['the tray leads to a page', () => {}, async (browser) => {
    await browser.run('dispatchEvent(new CustomEvent("punch-go", { detail: "receive" }))')
    await browser.until('document.activeElement.id === "code"')
  }],
  ['text of others is only text', (all) => {
    const evil = '<img src=x onerror=alert(1)>\u202etxt.exe'
    all.devices[0]!.name = evil
    all.history[0]!.files[0]!.name = evil
    all.overview.picked = [{ id: 'f', file: file(evil) }]
    one({ id: 'c', kind: 'chat', peer: { id: 'd1', name: evil } })(all)
    all.messages.c = [{ mine: false, text: evil, time: hosted.since }]
  }, async (browser) => {
    for (const key of ['1', '2', '3', '4', '5', '6']) {
      await browser.key(`Ctrl+${key}`)
      await settle(browser)
      assert.equal(await browser.run('document.querySelectorAll("img, a, iframe").length'), 0)
      assert(key === '5' || !(await browser.run('document.body.innerText')).includes('\u202e'), `page ${key}`)
    }
  }],
  ['nobody can answer yes too early', () => {}, async (browser) => {
    const yes = '[...document.querySelectorAll("button")].find((it) => it.textContent === "Accept")'
    assert.equal(await browser.run('document.activeElement.tagName'), 'H1')
    for (const key of ['Enter', ' ']) await browser.key(key)
    // Another window comes to the front, and then this one again. All in one
    // go, because a busy computer would press too late from out here.
    const [pressed, pause] = await browser.run(`(async () => {
      dispatchEvent(new Event('blur')); dispatchEvent(new Event('focus'))
      const began = performance.now(), yes = ${yes}
      await new Promise((done) => setTimeout(done))
      const pressed = yes.ariaDisabled
      yes.click()
      await new Promise((done) => new MutationObserver(done).observe(yes, { attributes: true }))
      return [pressed, performance.now() - began]
    })()`)
    assert.equal(pressed, 'true')
    assert(pause > 650, `only ${pause} ms`)
    assert.deepEqual(await calls(browser), [])
    await browser.until(`${yes}.ariaDisabled === 'false'`)
    await browser.key('Tab')
    assert.equal(await focus(browser), 'Decline')
    await browser.key('Tab')
    await browser.key('Enter')
    assert.deepEqual(await calls(browser), [['answer', { reply: { yes: true, chosen: [] } }]])
  }, 'question'],
  ['Escape is the safe answer', () => {}, async (browser) => {
    await browser.key('Escape')
    assert.deepEqual(await calls(browser), [['answer', { reply: { yes: false, chosen: [] } }]])
  }, 'question'],
  ['one file has nothing to tick', (all) => { all.sheet.choices = [{ text: 'a.pdf', detail: '1 KB', chosen: true, careful: false }]; all.sheet.details = ['Saved in: Downloads'] }, async (browser) => {
    assert(!(await browser.run('!!document.querySelector("input")')))
    await tabTo(browser, 'Accept')
    await browser.until('document.activeElement.ariaDisabled === "false"')
    await browser.key('Enter')
    assert.deepEqual(await calls(browser), [['answer', { reply: { yes: true, chosen: [0] } }]])
  }, 'question'],
  ['the sign stops everybody', () => {}, async (browser) => {
    await browser.until('document.querySelector(".who p")')
    await tabTo(browser, 'Stop')
    await browser.key('Enter')
    assert.deepEqual(await calls(browser), [['sign_stop', null]].map(([it]) => [it, {}]))
  }, 'sign'],
]

async function perform(browser: Browser, [name, set, work, page]: Task) {
  try {
    await browser.size(1120, 740)
    // With everything that moves, which is what most people see.
    await browser.still(false)
    await enter(browser, { name, set, page })
    await work(browser)
    if (args.shots) writeFileSync(join(args.shots, `task-${name.replaceAll(' ', '-')}.png`), await browser.picture())
    assert.deepEqual(browser.problems, [])
    checks += 1
  } catch (error) {
    fail(`task "${name}": ${error instanceof Error ? error.message : error}`)
  }
}

// ─── All of it, in a few browsers next to each other ───

const jobs = [
  ...scenes.filter((it) => it.name.includes(args.only)).map((it) => (browser: Browser) => look(browser, it)),
  ...tasks.filter(([name]) => name.includes(args.only)).map((it) => (browser: Browser) => perform(browser, it)),
]
const began = Date.now()
await Promise.all([1, 2, 3].map(async () => {
  const browser = await Browser.start()
  try {
    for (let job = jobs.shift(); job; job = jobs.shift()) await job(browser)
    const outside = browser.requests.filter((it) => !it.startsWith(address) && !it.startsWith('data:'))
    if (outside.length) fail(`asked the network for ${outside.join(', ')}`)
  } finally {
    await browser.end()
  }
}))
server.close()
console.log(`${checks} checks, ${failures} problems, ${((Date.now() - began) / 1000).toFixed(0)} s`)
process.exitCode = failures ? 1 : 0
