// Opens every screen of the Android app in a browser on this computer, with
// `fake.js` instead of Rust. It checks what a person with large text or a screen
// reader needs, and does what fingers do. Build first:
//
//   TAURI_ENV_PLATFORM=android npm run build
//   node test/phone-screens.ts [--shots <folder>] [--browser <chrome or edge>] [--only <screen>] [--part screens|flows]
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:http'
import { tmpdir } from 'node:os'
import { extname, join, normalize } from 'node:path'
import { parseArgs } from 'node:util'

const { values: args } = parseArgs({
  options: { shots: { type: 'string' }, browser: { type: 'string' }, only: { type: 'string', default: '' }, part: { type: 'string' } },
})
const places = [
  args.browser,
  'C:/Program Files (x86)/Microsoft/Edge/Application/msedge.exe',
  'C:/Program Files/Google/Chrome/Application/chrome.exe',
  '/usr/bin/google-chrome',
  '/usr/bin/chromium',
  '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
]
const browser = places.find((it) => it && existsSync(it))
assert(browser, 'no browser was found, see --browser')
if (args.shots) mkdirSync(args.shots, { recursive: true })
const dist = new URL('../dist/', import.meta.url)
const fake = readFileSync(new URL('fake.js', import.meta.url), 'utf8')

// ─── What to look at ───

/** The version for phones without touching and notifications. */
const BASIC = `{ answers: { this_device: { name: 'Pixel 6', hosting: false, can_host: false, can_paste: true, can_control: false, television: false, basic: true, administrator: false, idle_minutes: 15, max_minutes: 120 } } }`
type Scene = { name: string; page?: string; screen?: object; make?: string }
const CODE = `{ is: 'code', code: '7421-K7M-Q2X' }`
const over = (it: string) => `{ sessions: [session({ ${it} })] }`
const at = (name: string, screen: object = { at: name }): Scene => ({ name, screen })
const s = (name: string, it: string): Scene => ({ name, screen: { at: 'session', id: 's' }, make: over(it) })
const PICKED = `[{ id: '1', file: file('Holiday photos from the summer in the mountains.zip', 48200000) }, { id: '2', file: file('setup.exe', 1200000, 'high') }]`
const SAVED = `[{ id: '3000-pc', device: 'pc', port: 3000, protocol: 'tcp', name: 'Jellyfin', local_port: 3000 }]`
const USED = `kind: 'use_port', files: [], progress: null, port: { port: 3000, protocol: 'tcp', name: 'Web server', local_port: 3000 }, streams: 1, traffic: 1_400_000`
const several = (...all: string[]) =>
  `{ sessions: [${all.map((it, index) => `session({ id: 's${index}', group: 'g', kind: 'send', peer: [{ id: 'pc', name: 'Studio PC' }, { id: 'phone', name: devices[1].name }, { id: 'old', name: 'Kitchen' }][${index}], ${it} })`).join(', ')}] }`
/** One code for several people. The first state is the one of the code. */
const crowd = (kind: string, host: string, ...all: string[]) =>
  `{ sessions: [session({ id: 'g', group: 'g', kind: '${kind}', peer: null, connection: null, progress: null, state: ${host}${kind === 'collect' ? ', files: []' : ''} }), ${all.map((it, index) => `session({ id: 'p${index}', group: 'g', kind: '${kind === 'collect' ? 'receive' : 'send'}', peer: null, guest: ['Ann', 'Bo with a very long name for a person', null][${index}], words: ['apple', 'river', 'stone', 'cloud'], ${it} })`).join(', ')}] }`
const JOINING = `peer: null, guest: 'Studio PC', words: ['apple', 'river', 'stone', 'cloud'], connection: null, progress: null`
const scenes: Scene[] = [
  { name: 'first', make: '{ answers: { devices: [], history: [] } }' },
  { name: 'home', make: over('') },
  at('receive'), at('receive-port', { at: 'receive', for: 'ports' }), at('pair'), at('guide'), at('network'), at('vibration'), at('devices'), at('history'), at('settings'),
  at('send'), at('chats', { at: 'chat' }), at('terminals', { at: 'terminal' }), at('ports'),
  ...['chat', 'terminal', 'ports'].map((it) => ({ ...at(`${it}-none`, { at: it }), make: '{ answers: { devices: [] } }' })),
  { ...at('chats-open', { at: 'chat' }), make: over(`kind: 'chat', files: [], progress: null`) },
  { ...at('ports-open', { at: 'ports' }), make: over(`kind: 'use_port', files: [], progress: null, port: { port: 3000, protocol: 'tcp', name: 'Web server', local_port: 3000 }`) },
  { ...at('ports-saved', { at: 'ports' }), make: `{ saved: ${SAVED} }` },
  { ...at('port-saved', { at: 'session', id: 's' }), make: `{ saved: ${SAVED}, sessions: [session({ ${USED} })] }` },
  { ...at('device-unasked', { at: 'device', id: 'pc' }), make: `{ answers: { devices: [{ ...devices[0], unasked_files: true }, devices[1]] } }` },
  { ...at('device-clipboard', { at: 'device', id: 'pc' }), make: `{ answers: { devices: [{ ...devices[0], permissions: ['files', 'clipboard'], unasked_text: true }, devices[1]] } }` },
  { ...at('device-notices', { at: 'device', id: 'pc' }), make: `{ answers: { devices: [{ ...devices[0], notified: true }, devices[1]] } }` },
  s('received-unasked', `kind: 'receive', unasked: true, state: { is: 'done' }, saved: ['Beach.jpg'], files: [file('Beach.jpg', 2400000)]`),
  { ...at('history-unasked', { at: 'history' }), make: `{ answers: { history: [past({ kind: 'receive', unattended: true, files: [{ name: 'Beach.jpg', size: 2400000 }] }), past({ kind: 'use_port', port: 3000, files: [], traffic: 48200000 }), past({ kind: 'send_clipboard', files: [] })] } }` },
  { ...at('terminals-strict', { at: 'terminal' }), make: `{ answers: { look: { permissions: [], ports: [] } } }` },
  { ...at('send-files', { at: 'send' }), make: `{ picked: ${PICKED} }` },
  { ...at('send-folder', { at: 'send' }), make: `{ picked: [{ id: 'f', file: { ...file('Summer in the mountains', 2_400_000_000), folder: { files: 312, folders: 14, risky: [], left_out: 2 } } }] }` },
  { ...at('send-link', { at: 'text' }), make: `{ offered: { id: '1', bytes: 60, lines: 1, link: 'https://example.org/a/very/long/way/to/a/page/that/does/not/fit?with=more' } }` },
  { ...at('send-text', { at: 'text' }), make: `{ offered: { id: '1', bytes: 60, lines: 4, link: null } }` },
  { ...at('device-ring', { at: 'device', id: 'phone' }), make: `{ answers: { online: ['pc', 'phone'], look: { permissions: ['files', 'find'], ports: [], battery: { percent: 72, charging: true } } } }` },
  { ...at('send-device', { at: 'send', to: 'pc' }), make: `{ picked: ${PICKED} }` },
  { ...at('devices-none', { at: 'devices' }), make: '{ answers: { devices: [] } }' },
  { ...at('history-none', { at: 'history' }), make: '{ answers: { history: [] } }' },
  at('device', { at: 'device', id: 'pc' }), { ...at('device-strict', { at: 'device', id: 'pc' }), make: `{ sessions: [session({ kind: 'use_port', files: [], progress: null, port: { port: 3000, protocol: 'tcp', name: 'Web server', local_port: 3000 } })], answers: { look: { permissions: [], ports: [{ port: 3000, protocol: 'tcp', name: 'Web server' }] } } }` }, at('device-away', { at: 'device', id: 'phone' }),
  { ...at('settings-reach', { at: 'settings' }), make: '{ answers: { reach: { on: true, limited: true } } }' },
  at('edit-name', { at: 'edit', what: 'name' }), at('edit-device', { at: 'edit', what: 'device', id: 'phone' }), at('edit-server', { at: 'edit', what: 'server' }),
  { ...at('several', { at: 'several', group: 'g' }), make: several(`state: { is: 'done' }`, `progress: { done: 31, total: 48 }`, `state: { is: 'asking' }, progress: null`) },
  { ...at('several-over', { at: 'several', group: 'g' }), make: several(`state: { is: 'done' }`, `state: { is: 'declined' }, progress: null`, `state: { is: 'failed', error: { code: 'not_reachable', message: 'x' } }, progress: null`) },
  { name: 'home-several', make: several(`state: { is: 'done' }`, `progress: { done: 31, total: 48 }`, `state: { is: 'asking' }, progress: null`) },
  { ...at('collect', { at: 'several', group: 'g' }), make: crowd('collect', CODE) },
  { ...at('collect-some', { at: 'several', group: 'g' }), make: crowd('collect', CODE, `progress: { done: 31, total: 48 }`, `state: { is: 'question', id: 'q' }, progress: null`, `state: { is: 'joining' }, files: [], progress: null`) },
  { ...at('collect-over', { at: 'several', group: 'g' }), make: crowd('collect', `{ is: 'done' }`, `state: { is: 'done' }, saved: ['Ann']`, `state: { is: 'declined' }, progress: null`) },
  { ...at('collect-failed', { at: 'several', group: 'g' }), make: crowd('collect', `{ is: 'failed', error: { code: 'offline', message: 'x' } }`) },
  { ...at('hand-out', { at: 'several', group: 'g' }), make: crowd('hand_out', CODE) },
  { ...at('hand-out-preparing', { at: 'several', group: 'g' }), make: crowd('hand_out', `{ is: 'preparing' }`) },
  { name: 'home-collect', make: crowd('collect', CODE, `progress: { done: 31, total: 48 }`) },
  s('join-send', `kind: 'send', files: [], state: { is: 'joining' }, ${JOINING}`),
  s('join-get', `kind: 'receive', files: [], state: { is: 'joining' }, ${JOINING}`),
  s('join-asking', `kind: 'send', state: { is: 'asking' }, ${JOINING}`),
  s('preparing', `kind: 'send', peer: null, state: { is: 'preparing' }`),
  s('code-send', `kind: 'send', peer: null, connection: null, state: ${CODE}`),
  s('code-pair', `kind: 'pair', files: [], peer: null, state: ${CODE}`),
  s('calling', `kind: 'send', state: { is: 'calling' }`),
  s('asking', `kind: 'send', state: { is: 'asking' }`),
  s('question', `state: { is: 'question', id: 'q' }`),
  s('trying', `state: { is: 'trying' }, connection: null`),
  s('receiving', ''),
  s('sending-relay', `kind: 'send', connection: 'relay'`),
  s('lost', `kind: 'send', peer: null, state: { is: 'lost', code: '7421-K7M-Q2X' }`),
  s('received', `state: { is: 'done' }, saved: ['Holiday photos from the summer in the mountains (1).zip']`),
  s('received-risky', `state: { is: 'done' }, files: [file('setup.exe', 5, 'high')], saved: ['setup.exe']`),
  s('sent', `kind: 'send', state: { is: 'done' }`),
  s('declined', `kind: 'send', state: { is: 'declined' }`),
  s('declined-here', `state: { is: 'declined' }`),
  { ...at('device-basic', { at: 'device', id: 'pc' }), make: BASIC },
  s('screen-seen', `kind: 'hosted_phone', files: [], progress: null, touches: false`),
  at('tv-look', { at: 'tv' }),
  { ...at('tv-list', { at: 'tv' }), make: `{ answers: { find_tvs: [{ id: 'a', name: 'Living room', model: 'Chromecast', through: null }, { id: 'b', name: 'A very long name of a TV that does not fit into one line', model: 'Google TV', through: null }, { id: 'c', name: 'Bedroom', model: 'Chromecast', through: 'Work laptop' }] } }` },
  s('tv-starting', `kind: 'tv', peer: null, files: [], progress: null, state: { is: 'calling' }`),
  s('tv-shown', `kind: 'tv', peer: null, guest: 'Living room', files: [], progress: null`),
  s('tv-over', `kind: 'tv', peer: null, guest: 'Living room', files: [], progress: null, state: { is: 'done' }`),
  s('tv-failed', `kind: 'tv', peer: null, files: [], progress: null, state: { is: 'failed', error: { code: 'not_reachable', message: 'x' } }`),
  s('screen-used', `kind: 'hosted_phone', files: [], progress: null, touches: true, types: true`),
  s('failed', `kind: 'send', state: { is: 'failed', error: { code: 'no_direct_path', message: 'x' } }`),
  s('failed-partly', `kind: 'receive', unasked: true, saved: ['Beach.jpg', 'Sunset.jpg'], files: [file('Beach.jpg', 2400000), file('Sunset.jpg', 2400000), file('Long.mp4', 900000000)], state: { is: 'failed', error: { code: 'lost', message: 'x' } }`),
  s('failed-relay', `kind: 'send', can_relay: true, state: { is: 'failed', error: { code: 'no_direct_path', message: 'x' } }`),
  s('stopped', `state: { is: 'stopped' }`),
  s('port-shared', `kind: 'share_port', files: [], progress: null, port: { port: 8080, protocol: 'tcp', name: '', local_port: null }, streams: 2, traffic: 48_200_000`),
  s('port-used', `kind: 'use_port', files: [], progress: null, port: { port: 3000, protocol: 'tcp', name: 'Web server', local_port: 3000 }, streams: 1, traffic: 1_400_000`),
  s('port-udp', `kind: 'use_port', files: [], progress: null, port: { port: 27015, protocol: 'udp', name: '', local_port: 27015 }, streams: 0`),
  s('port-closed', `kind: 'use_port', files: [], state: { is: 'done' }, port: { port: 3000, protocol: 'tcp', name: 'Web server', local_port: 3000 }`),
  s('text-sent', `kind: 'send_clipboard', files: [], progress: null, state: { is: 'done' }`),
  s('text-taken', `kind: 'receive_clipboard', files: [], progress: null, state: { is: 'done' }`),
  s('text-declined', `kind: 'receive_clipboard', files: [], progress: null, state: { is: 'declined' }`),
  s('paired', `kind: 'pair', files: [], state: { is: 'done' }`),
  { ...s('paired-reach', `kind: 'pair', files: [], state: { is: 'done' }`), make: `{ sessions: [session({ kind: 'pair', files: [], state: { is: 'done' } })], answers: { reach: { on: true, limited: true } } }` },
  { name: 'chat', screen: { at: 'session', id: 's' }, make: `{ sessions: [session({ kind: 'chat', files: [], progress: null })], answers: { messages: [{ mine: false, text: 'Is the file there?', time: '2026-06-15T10:00:00Z' }, { mine: true, text: 'Yes. https://example.org/a/very/long/address/that/does/not/fit/into/one/line', time: '2026-06-15T10:01:00Z' }] } }` },
  { name: 'chat-over', screen: { at: 'session', id: 's' }, make: `{ sessions: [session({ kind: 'chat', files: [], state: { is: 'done' } })], answers: { messages: [{ mine: false, text: 'Bye', time: '2026-06-15T10:00:00Z' }] } }` },
  { name: 'terminal', page: 'terminal.html' },
  { name: 'terminal-asking', page: 'terminal.html', make: `{ terminal: { state: { is: 'asking' } } }` },
  { name: 'terminal-over', page: 'terminal.html', make: `{ terminal: { state: { is: 'done' }, end: 'idle' } }` },
  at('remote', { at: 'remote', id: 'pc' }),
  { ...at('remote-locked', { at: 'remote', id: 'pc' }), make: `{ answers: { look: { permissions: ['media'], ports: [] } } }` },
  { name: 'pointer', page: 'pointer.html' },
  { name: 'pointer-asking', page: 'pointer.html', make: `{ pointer: { state: { is: 'asking' } } }` },
  { name: 'pointer-paused', page: 'pointer.html', make: `{ pointer: { paused: true } }` },
  { name: 'pointer-over', page: 'pointer.html', make: `{ pointer: { state: { is: 'done' }, end: 'stopped' } }` },
  { name: 'terminal-relay', page: 'terminal.html', make: `{ terminal: { can_relay: true, state: { is: 'failed', error: { code: 'no_direct_path', message: 'x' } } } }` },
]
// The same app on a TV, with a page for a remote control.
const TV = `this_device: { name: 'Living room', television: true }`
const tv = (name: string, it = '', more = ''): Scene => ({ name: `tv-${name}`, page: 'television.html', make: `{ ${more} answers: { ${TV}, ${it} } }` })
const MAY = `devices: [{ ...devices[0], permissions: ['tv'] }, devices[1]]`
scenes.push(
  tv('first', 'devices: []'),
  tv('home', `${MAY}, reach: { on: true, limited: false }`),
  tv('code', 'devices: []', `sessions: [session({ kind: 'pair', files: [], peer: null, state: ${CODE} })],`),
  tv('pairing', 'devices: []', `sessions: [session({ kind: 'pair', files: [], peer: null, state: { is: 'question', id: 'q' } })],`),
  tv('failed', 'devices: []', `sessions: [session({ kind: 'pair', files: [], peer: null, state: { is: 'declined' } })],`),
)
const looks = [
  { name: 'small', width: 360, height: 640, text: 16 },
  { name: 'phone', width: 412, height: 892, text: 16 },
  { name: 'large-text', width: 360, height: 740, text: 32 },
  { name: 'wide', width: 844, height: 390, text: 16 },
]

// ─── The browser ───

const types: Record<string, string> = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.woff': 'font/woff', '.woff2': 'font/woff2', '.svg': 'image/svg+xml', '.png': 'image/png' }
const server = createServer((request, response) => {
  const path = normalize(new URL(request.url!, 'http://x').pathname).replace(/^[\\/]+/, '') || 'index.html'
  try {
    const body = readFileSync(new URL(path.replaceAll('\\', '/'), dist))
    response.writeHead(200, { 'content-type': types[extname(path)] ?? 'application/octet-stream' }).end(body)
  } catch {
    response.writeHead(404).end()
  }
})
await new Promise<void>((done) => server.listen(0, '127.0.0.1', done))
const origin = `http://127.0.0.1:${(server.address() as { port: number }).port}`

// Never longer than this, whatever hangs.
setTimeout(() => {
  console.log('not ok: this took too long')
  child.kill()
  process.exit(1)
}, 180_000).unref()
const profile = mkdtempSync(join(tmpdir(), 'punch-screens-'))
const child = spawn(browser, ['--headless=new', '--disable-gpu', '--no-first-run', '--no-sandbox', '--hide-scrollbars', '--disable-extensions', '--disable-features=BackForwardCache,msEdgeSidebarV2', '--renderer-process-limit=3', '--remote-debugging-port=0', `--user-data-dir=${profile}`, 'about:blank'])
const address = await new Promise<string>((done, failed) => {
  let said = ''
  child.stderr.on('data', (data) => {
    said += data
    const found = /ws:\/\/\S+/.exec(said)
    if (found) done(found[0])
  })
  child.on('exit', () => failed(new Error(`the browser ended: ${said}`)))
})
const socket = new WebSocket(address)
await new Promise((done) => (socket.onopen = done))
let next = 1
const open = new Map<number, (it: any) => void>()
socket.onmessage = ({ data }) => {
  const it = JSON.parse(String(data))
  open.get(it.id)?.(it)
  open.delete(it.id)
}
const send = (method: string, params: object = {}, sessionId?: string) =>
  new Promise<any>((done, failed) => {
    const id = next++
    open.set(id, (it) => (it.error ? failed(new Error(`${method}: ${it.error.message}`)) : done(it.result)))
    socket.send(JSON.stringify({ id, method, params, sessionId }))
  })
const sleep = (time: number) => new Promise((done) => setTimeout(done, time))

class Tab {
  id = ''
  /** The person asked for less movement. */
  still = true
  static async open() {
    const tab = new Tab()
    // In a window of its own: a tab behind another one is hidden, and then the
    // browser does not tell the page that something has another size.
    const { targetId } = await send('Target.createTarget', { url: 'about:blank', newWindow: true })
    tab.id = (await send('Target.attachToTarget', { targetId, flatten: true })).sessionId
    await tab.do('Page.enable')
    return tab
  }
  do(method: string, params: object = {}) {
    return send(method, params, this.id)
  }
  async run(expression: string): Promise<any> {
    const { result, exceptionDetails } = await this.do('Runtime.evaluate', { expression, awaitPromise: true, returnByValue: true })
    if (exceptionDetails) throw new Error(exceptionDetails.exception?.description ?? exceptionDetails.text)
    return result.value
  }
  async until(what: string, expression: string) {
    for (let i = 0; i < 100; i++) {
      if (await this.run(expression).catch(() => false)) return
      await sleep(50)
    }
    throw new Error(`waited in vain for ${what}; the page says: ${await this.run('document.body.innerText')}`)
  }
  #script = ''
  async show(scene: Scene, look = looks[1]!) {
    await this.do('Emulation.setDeviceMetricsOverride', { width: look.width, height: look.height, deviceScaleFactor: 1, mobile: true })
    await this.do('Page.setFontSizes', { fontSizes: { standard: look.text, fixed: look.text } })
    await this.do('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-reduced-motion', value: this.still ? 'reduce' : 'no-preference' }] })
    if (this.#script) await this.do('Page.removeScriptToEvaluateOnNewDocument', { identifier: this.#script })
    const source = `if (location.protocol === 'http:') { window.fakeScene = ${JSON.stringify(scene)};
      window.fakeErrors = [];
      // The browser says that it measures something again for the next picture, which is no error.
      addEventListener('error', (it) => it.message.startsWith('ResizeObserver loop') || fakeErrors.push(it.message));
      addEventListener('unhandledrejection', (it) => fakeErrors.push(String(it.reason?.message ?? it.reason)));
      ${fake} }`
    this.#script = (await this.do('Page.addScriptToEvaluateOnNewDocument', { source })).identifier
    await this.do('Page.navigate', { url: `${origin}/${scene.page ?? 'index.html'}?${scene.name}` })
    await this.until(scene.name, `location.search === '?${scene.name}' && document.querySelector('main h1') && (${!!scene.page} || fakeCalls.length > 1)`)
    assert.equal(await this.run('document.visibilityState'), 'visible')
    await this.run('document.fonts.ready.then(() => new Promise((done) => setTimeout(done, 80)))')
  }
  async tap(name: string) {
    const it = JSON.stringify(name)
    await this.until(`the button ${name}`, `(() => {
      const all = [...document.querySelectorAll('button, [role=switch]')].filter((it) => !it.disabled)
      const said = (it) => (it.getAttribute('aria-label') ?? it.innerText).trim().toLowerCase()
      const found = all.find((it) => said(it) === ${it}.toLowerCase()) ?? all.find((it) => said(it).startsWith(${it}.toLowerCase()))
      found?.click()
      return !!found
    })()`)
  }
  title = (text: string) => this.until(`the title ${text}`, `document.querySelector('main h1')?.innerText.toLowerCase() === ${JSON.stringify(text.toLowerCase())}`)
  says = (text: string) => this.until(`the words ${text}`, `document.body.innerText.toLowerCase().includes(${JSON.stringify(text.toLowerCase())})`)
  calls = (command: string) => this.run(`fakeCalls.filter((it) => it[0] === ${JSON.stringify(command)}).map((it) => it[1])`)
  async type(field: string, text: string) {
    await this.run(`(() => { const it = document.querySelector(${JSON.stringify(field)}); it.focus(); it.select?.() })()`)
    for (const it of text) await this.do('Input.dispatchKeyEvent', { type: 'char', text: it })
  }
  async shot(name: string) {
    if (!args.shots) return
    const { data } = await this.do('Page.captureScreenshot', { format: 'png' })
    writeFileSync(join(args.shots, `${name}.png`), Buffer.from(data, 'base64'))
  }
}

// ─── What has to be true on every screen ───

const examine = `(() => {
  const wrong = [...fakeErrors.map((it) => 'error: ' + it)]
  const main = document.querySelector('main')
  const name = (it) => (it.getAttribute('aria-label') || it.innerText || it.className || it.tagName).trim().slice(0, 40)
  const shown = (it) => { const at = it.getBoundingClientRect(); return at.width > 1 && at.height > 1 && getComputedStyle(it).visibility !== 'hidden' }
  if (document.documentElement.scrollWidth > innerWidth) wrong.push('wider than the screen: ' + document.documentElement.scrollWidth)
  if (document.documentElement.scrollHeight > innerHeight + 1) wrong.push('the page scrolls: ' + [...document.querySelectorAll('body *')].filter((it) => it.getBoundingClientRect().bottom > innerHeight + 1 && !it.closest('.scroll')).map((it) => it.outerHTML.slice(0, 60)).slice(0, 4))
  const top = (it) => { const at = it.getBoundingClientRect(); const hit = document.elementFromPoint(at.x + at.width / 2, at.y + at.height / 2); return !hit || it.contains(hit) }
  for (const it of main.querySelectorAll('button, input, [role=switch]')) {
    if (!shown(it) || it.closest('.xterm')) continue
    const at = it.getBoundingClientRect()
    if (at.height < 47.5 || at.width < 47.5) wrong.push('too small to tap: ' + name(it) + ' ' + Math.round(at.width) + 'x' + Math.round(at.height))
    if (!(it.getAttribute('aria-label') || it.textContent.trim())) wrong.push('has no name: ' + it.outerHTML.slice(0, 90))
    if (at.right > innerWidth + 1 || at.left < -1) wrong.push('beside the screen: ' + name(it))
    if (!it.closest('.scroll, .mid') && (at.bottom > innerHeight + 1 || at.top < -1)) wrong.push('out of reach: ' + name(it))
  }
  for (const it of main.querySelectorAll('*')) {
    if (it.closest('.xterm, .sr, svg') || !shown(it)) continue
    const style = getComputedStyle(it)
    const own = [...it.childNodes].some((node) => node.nodeType === 3 && node.data.trim())
    if (own && it.scrollWidth > it.clientWidth + 1 && style.display !== 'inline' && it.clientWidth) wrong.push('cut off: ' + name(it))
    if (own && parseFloat(style.fontSize) < 14 * (parseFloat(getComputedStyle(document.documentElement).fontSize) / 16) * (it.closest('.keys, .tabs, .live') ? 0.5 : 1) - 0.6) wrong.push('small text: ' + name(it) + ' ' + style.fontSize)
    if (it.classList.contains('scroll') && it.clientHeight < 90 && it.scrollHeight > it.clientHeight + 1) wrong.push('almost no room to scroll: ' + it.clientHeight)
  }
  const h1 = [...document.querySelectorAll('h1')]
  if (h1.length !== 1) wrong.push(h1.length + ' titles')
  return wrong
})()`

const problems: string[] = []
const report = (it: string) => {
  problems.push(it)
  console.log(`not ok: ${it}`)
}
const screens = [{ name: '1080p', width: 960, height: 540, text: 16 }, { name: 'large-text', width: 960, height: 540, text: 24 }]
const work = scenes.filter((it) => it.name.startsWith(args.only)).flatMap((scene) => (scene.page === 'television.html' ? screens : looks).map((look) => ({ scene, look })))
async function examineAll() {
  const tab = await Tab.open()
  for (let it = work.shift(); it; it = work.shift()) {
    const name = `${it.scene.name}-${it.look.name}`
    try {
      await tab.show(it.scene, it.look)
      const wrong = await tab.run(examine)
      for (const it of wrong) report(`${name}: ${it}`)
      await tab.shot(name)
    } catch (error) {
      report(`${name}: ${error}`)
    }
  }
}

// ─── What people do ───

const flows: Record<string, (tab: Tab) => Promise<void>> = {
  // First, because a tab remembers 50 pages at most, and this counts them.
  async 'the main page comes back after a terminal'(tab) {
    await tab.show({ name: 'return' })
    const entries = await tab.run('history.length')
    await tab.run(`location.href = '/terminal.html'`).catch(() => {})
    await tab.until('the terminal', `location.pathname === '/terminal.html' && document.querySelector('.xterm') && history.length > ${entries + 1}`)
    await tab.run('history.go(-2)')
    await tab.title('Punch')
  },
  async 'a remote control goes through the page of a TV'(tab) {
    const key = async (name: string) => {
      const event = { key: name, code: name, windowsVirtualKeyCode: { ArrowDown: 40, ArrowUp: 38, Enter: 13 }[name] }
      await tab.do('Input.dispatchKeyEvent', { type: 'keyDown', ...event, ...(name === 'Enter' ? { text: '\r' } : {}) })
      await tab.do('Input.dispatchKeyEvent', { type: 'keyUp', ...event })
    }
    const on = (text: string) => tab.until(`the remote control on ${text}`, `document.activeElement.innerText.startsWith(${JSON.stringify(text)})`)
    await tab.show(tv('remote', MAY), screens[0])
    await on('Studio PC')
    await key('ArrowUp')
    await on('Studio PC')
    await key('Enter')
    await tab.title('Studio PC')
    await on('Do not let it')
    await key('Enter')
    await tab.until('the end of it', `fakeCalls.some(([name]) => name === 'deny')`)
    assert.deepEqual(await tab.calls('deny'), [{ device: 'pc', permission: 'tv' }])
    await tab.run('history.back()')
    await tab.title('Living room')
    for (let i = 0; i < 2; i++) await key('ArrowDown')
    await on('Pair a device')
    await key('Enter')
    await tab.run(`fakeSession({ kind: 'pair', files: [], peer: null, state: ${CODE} })`)
    await tab.says('7421-K7M-Q2X')
    await on('Cancel')
    // Both said that the words are the same. Punch asks for the permission by
    // itself. Only after a yes, this page asks for the rest, and only once.
    await tab.run(`fakeDevices({ permissions: [] })`)
    await tab.run(`fakeSession({ kind: 'pair', files: [], peer: { id: 'pc', name: 'Studio PC' }, state: { is: 'done' } })`)
    await tab.title('Living room')
    await tab.until('the end of the pairing', `fakeCalls.some(([name]) => name === 'dismiss')`)
    await sleep(200)
    assert.deepEqual(await tab.calls('set_reach'), [])
    await tab.run(`fakeDevices({ permissions: ['tv'] })`)
    await tab.until('the question', `fakeCalls.some(([name]) => name === 'set_reach')`)
    await tab.run(`fakeDevices({ permissions: ['tv'] })`)
    await sleep(200)
    assert.deepEqual(await tab.calls('ask_permissions'), [])
    assert.deepEqual(await tab.calls('set_reach'), [{ on: true }])
    await key('ArrowDown')
    assert.equal(await tab.run('document.querySelectorAll("main button:focus").length'), 1)
  },
  async 'back goes through the screens'(tab) {
    await tab.show({ name: 'back' })
    await tab.tap('Devices')
    await tab.title('Devices')
    await tab.tap('Pair a device')
    await tab.title('Pair a device')
    await tab.run('history.back()')
    await tab.title('Devices')
    assert.equal(await tab.run('document.activeElement.tagName'), 'H1')
    await tab.run('history.back()')
    await tab.title('Punch')
  },
  async 'a paired device gets another name'(tab) {
    await tab.show({ name: 'name', screen: { at: 'device', id: 'pc' } })
    await tab.tap('Studio PC. Change the name')
    await tab.title('Your name for it')
    await tab.type('#edit input', 'My computer')
    await tab.tap('Save')
    await tab.title('Device')
    assert.deepEqual(await tab.calls('rename_device'), [{ device: 'pc', name: 'My computer' }])
  },
  async 'the basic version offers neither its screen nor notifications'(tab) {
    const offers = (text: string) => tab.run(`document.body.innerText.includes(${JSON.stringify(text)}) || !!document.querySelector('[aria-label^=${JSON.stringify(text)}]')`)
    for (const basic of [true, false]) {
      const make = basic ? BASIC : '{}'
      await tab.show({ name: `device-${basic}`, screen: { at: 'device', id: 'pc' }, make })
      await tab.says('Files')
      for (const it of ['Show my notifications', 'May show and use the screen']) assert.equal(await offers(it), !basic, it)
    }
  },
  async 'this phone goes to a TV'(tab) {
    await tab.show({ name: 'tv', make: `{ sessions: [session({ id: 's', kind: 'tv', peer: null, files: [], progress: null, state: { is: 'calling' } })], answers: { find_tvs: [{ id: 'a', name: 'Living room', model: 'Chromecast', through: null }] } }` })
    await tab.tap('Devices')
    await tab.tap('Show on a TV')
    await tab.title('Show on a TV')
    await tab.tap('Living room')
    await tab.title('Starting')
    assert.deepEqual(await tab.calls('show_on_tv'), [{ id: 'a' }])
    await tab.run(`fakeSession({ id: 's', kind: 'tv', peer: null, guest: 'Living room', files: [], progress: null, state: { is: 'running' } })`)
    await tab.says('shows this phone')
    await tab.tap('Stop')
    await tab.until('the end of it', `fakeCalls.some(([name, it]) => name === 'stop' && it.id === 's')`)
  },
  async 'notifications need a yes, and then Android'(tab) {
    await tab.show({ name: 'notices', screen: { at: 'device', id: 'pc' } })
    await tab.tap('Show my notifications')
    await tab.until('the settings of Android', `fakeCalls.some(([name]) => name === 'open_notifications')`)
    assert.deepEqual(await tab.calls('ask_notifications'), [{ device: 'pc' }])
  },
  async 'a code is typed, wrong, and typed again'(tab) {
    await tab.show({ name: 'home' })
    await tab.tap('Receive')
    await tab.title('Receive')
    await tab.type('input', '7421k7mq2x')
    assert.equal(await tab.run(`document.querySelector('input').value`), '7421-K7M-Q2X')
    await tab.tap('Continue')
    await tab.title('Checking the code')
    await tab.run(`fakeSession({ kind: 'open', peer: null, files: [], state: { is: 'failed', error: { code: 'wrong_code', message: 'x' } } })`)
    await tab.until('the form', `document.querySelector('input')?.value === '7421-K7M-Q2X' && document.querySelector('[role=alert]')`)
    assert.equal((await tab.calls('dismiss')).length, 1)
    await tab.run(`fakeEvent({ type: 'session_removed', id: 's' })`)
    await tab.tap('Continue')
    await tab.run(`fakeSession({ kind: 'open', peer: null, files: [], state: { is: 'calling' } })`)
    await tab.run(`fakeSession({ state: { is: 'question', id: 'q' } })`)
    await tab.title('Punch asks you')
    await tab.run('fakeSession({})')
    await tab.title('Receiving')
    // Going on to the transfer is not leaving.
    assert.deepEqual(await tab.calls('stop'), [])
    await tab.run('history.back()')
    await tab.title('Punch')
    await tab.tap('Receive')
    await tab.title('Receive')
    assert.equal(await tab.run(`document.querySelector('input').value`), '', 'a used code came back')
  },
  async 'a code is scanned, and goes the way of one that was typed'(tab) {
    await tab.show({ name: 'scan' })
    await tab.tap('Receive')
    await tab.title('Receive')
    await tab.tap('Scan')
    await tab.title('Checking the code')
    assert.deepEqual(await tab.calls('open_code'), [{ code: '7421-K7M-Q2X' }])
    await tab.run(`fakeSession({ kind: 'open', peer: null, files: [], state: { is: 'failed', error: { code: 'nobody_waiting', message: 'x' } } })`)
    await tab.until('the form', `document.querySelector('input')?.value === '7421-K7M-Q2X' && document.querySelector('[role=alert]')`)
    // Closing the camera is no mistake, and typing still works after one.
    await tab.show({ name: 'closed', screen: { at: 'receive' }, make: '{ answers: { scan_code: null } }' })
    await tab.tap('Scan')
    await sleep(100)
    assert.equal(await tab.run(`document.querySelector('[role=alert]') === null`), true)
    await tab.show({ name: 'broken', screen: { at: 'receive' }, make: `{ answers: { scan_code: { throw: { code: 'other', message: 'x' } } } }` })
    await tab.tap('Scan')
    await tab.says('Nothing was scanned')
    await tab.type('input', '7421k7mq2x')
    await tab.tap('Continue')
    await tab.title('Checking the code')
  },
  async 'staying reachable shows what is true, also when it was changed elsewhere'(tab) {
    const on = `document.querySelector('[role=switch][aria-label="Stay reachable"]')?.getAttribute('aria-checked')`
    // The person said no to the question.
    await tab.show({ name: 'reach-no', screen: { at: 'settings' }, make: '{ answers: { set_reach: false } }' })
    await tab.until('the switch', `${on} === 'false'`)
    await tab.tap('Stay reachable')
    await tab.until('the answer', `fakeCalls.filter(([it]) => it === 'reach').length > 1`)
    assert.equal(await tab.run(on), 'false')
    await tab.show({ name: 'reach', screen: { at: 'settings' } })
    await tab.until('the switch', `${on} === 'false'`)
    await tab.tap('Stay reachable')
    await tab.until('that it is on', `${on} === 'true'`)
    await tab.tap('Android may hold this back')
    assert.equal((await tab.calls('open_battery')).length, 1)
    // The tile turned it off, and the person comes back to the app.
    await tab.run(`window.__TAURI_INTERNALS__.invoke('set_reach', { on: false }).then(() => document.dispatchEvent(new Event('visibilitychange')))`)
    await tab.until('that it is off', `${on} === 'false'`)
  },
  async 'the code comes back only to continue a lost transfer'(tab) {
    await tab.show({ name: 'lost' })
    await tab.tap('Receive')
    await tab.title('Receive')
    await tab.type('input', '7421k7mq2x')
    await tab.tap('Continue')
    await tab.title('Checking the code')
    await tab.run(`fakeSession({ peer: null, state: { is: 'failed', error: { code: 'lost', message: 'x' } } })`)
    await tab.title('Not received')
    await tab.tap('Try again')
    await tab.title('Receive')
    assert.equal(await tab.run(`document.querySelector('input').value`), '7421-K7M-Q2X')
    await tab.run('history.back()')
    await tab.title('Punch')
    await tab.tap('Receive')
    await tab.title('Receive')
    assert.equal(await tab.run(`document.querySelector('input').value`), '')
  },
  async 'several devices are ticked, and get the files together'(tab) {
    await tab.show({ name: 'ticks', screen: { at: 'send' }, make: `{ picked: ${PICKED}, answers: { is_metered: false } }` })
    await tab.tap('Studio PC')
    await tab.until('one tick', `document.querySelectorAll('[aria-checked=true]').length === 1`)
    await tab.tap('A tablet')
    await tab.tap('Studio PC')
    await tab.tap('Studio PC')
    await tab.tap('Send to 2 devices')
    await tab.until('the files on their way', `fakeCalls.some(([name]) => name === 'send_to_all')`)
    assert.deepEqual(await tab.calls('send_to_all'), [{ files: ['1', '2'], devices: ['phone', 'pc'] }])
    assert.deepEqual(await tab.calls('send'), [])
    assert.deepEqual(await tab.calls('unpick'), [])
    // A look at one of them leads back to all of them, and it stays there.
    await tab.show({ name: 'all', make: several(`state: { is: 'done' }`, `state: { is: 'asking' }, progress: null`) })
    await tab.tap('Open Holiday photos')
    await tab.title('Sending to 2 devices')
    await tab.run(`fakeSession({ id: 's1', group: 'g', kind: 'send', peer: { id: 'phone', name: 'Tablet' }, state: { is: 'declined' } })`)
    await tab.title('Sent to 1 of 2')
    await tab.tap('Studio PC')
    await tab.title('Sent')
    await tab.tap('Finished')
    await tab.title('Sent to 1 of 2')
    assert.deepEqual(await tab.calls('dismiss'), [])
    await tab.tap('Finished')
    await tab.title('Punch')
    assert.equal((await tab.calls('dismiss')).length, 2)
  },
  async 'one code collects files from several people'(tab) {
    await tab.show({ name: 'collects' })
    await tab.tap('Receive')
    await tab.run(`fakeSession({ id: 'g', group: 'g', kind: 'collect', peer: null, files: [], progress: null, state: ${CODE} })`)
    await tab.tap('From several people?')
    await tab.title('Collect files')
    await tab.run(`fakeSession({ id: 'p', group: 'g', kind: 'receive', peer: null, guest: 'Ann', words: [], state: { is: 'question', id: 'q' } })`)
    await tab.until('the one who came', `document.body.innerText.includes('Waiting for your yes')`)
    await tab.tap('Close the code')
    assert.deepEqual(await tab.calls('stop'), [{ id: 'g' }])
    await tab.run(`fakeSession({ id: 'g', group: 'g', kind: 'collect', peer: null, files: [], progress: null, state: { is: 'stopped' } })`)
    await tab.title('1 person is still here')
    await tab.run(`fakeSession({ id: 'p', group: 'g', kind: 'receive', peer: null, guest: 'Ann', words: [], saved: ['Ann'], state: { is: 'done' } })`)
    await tab.title('Files from 1 person')
    await tab.tap('Ann')
    await tab.until('the folder', `document.body.innerText.includes('Saved in Downloads/Punch/Ann.')`)
    await tab.tap('Finished')
    await tab.title('Files from 1 person')
    await tab.tap('Finished')
    await tab.title('Punch')
    assert.equal((await tab.calls('dismiss')).length, 2)
  },
  async 'picked files are for several people'(tab) {
    await tab.show({ name: 'hands', screen: { at: 'send' }, make: `{ picked: ${PICKED}, answers: { is_metered: false } }` })
    await tab.run(`fakeSession({ id: 'g', group: 'g', kind: 'hand_out', peer: null, progress: null, state: ${CODE} })`)
    await tab.tap('Several people')
    await tab.title('Send to several people')
    assert.deepEqual(await tab.calls('hand_out'), [{ files: ['1', '2'] }])
    assert.deepEqual(await tab.calls('unpick'), [])
  },
  async 'whoever joins types a name and chooses files'(tab) {
    await tab.show({ name: 'joins', screen: { at: 'session', id: 's' }, make: `{ answers: { is_metered: false, choose_files: ${PICKED} }, sessions: [session({ kind: 'send', files: [], state: { is: 'joining' }, ${JOINING} })] }` })
    await tab.title('Send files')
    await tab.tap('Choose files')
    await tab.until('two files', `document.body.innerText.includes('setup.exe')`)
    // They stay on this screen, and nothing goes without a name.
    await tab.title('Send files')
    assert.equal(await tab.run(`document.querySelector('.foot button').disabled`), true)
    await tab.run(`(() => { const it = document.querySelector('input'); it.value = 'Ann'; it.dispatchEvent(new Event('input', { bubbles: true })) })()`)
    await tab.until('the button', `!document.querySelector('.foot button').disabled`)
    await tab.run(`document.querySelector('.foot button').click()`)
    await tab.until('the answer', `fakeCalls.some(([name]) => name === 'join_group')`)
    assert.deepEqual(await tab.calls('join_group'), [{ id: 's', name: 'Ann', files: ['1', '2'] }])
    await tab.run(`fakeSession({ id: 's', kind: 'send', peer: null, guest: 'Studio PC', words: ['apple', 'river'], state: { is: 'asking' } })`)
    await tab.until('the words', `document.body.innerText.includes('apple river')`)
    assert.deepEqual(await tab.calls('unpick'), [])
  },
  async 'mobile data is asked about before sending'(tab) {
    await tab.show({ name: 'data', screen: { at: 'send' }, make: `{ picked: ${PICKED}, answers: { is_metered: true } }` })
    await tab.tap('Studio PC')
    await tab.tap('Send to Studio PC')
    await tab.until('the question', `document.querySelector('[role=dialog]')`)
    assert.equal((await tab.calls('send')).length, 0)
    await tab.tap('Not now')
    await sleep(100)
    assert.equal((await tab.calls('send')).length, 0)
    await tab.tap('Send to Studio PC')
    await tab.tap('Use ')
    await sleep(100)
    assert.deepEqual(await tab.calls('send'), [{ files: ['1', '2'], to: { with: 'device', id: 'pc' }, copies: 1 }])
    assert.deepEqual(await tab.calls('unpick'), [])
  },
  async 'the clipboard goes to a device, and the page never has the text'(tab) {
    await tab.show({ name: 'text', screen: { at: 'device', id: 'pc' } })
    await tab.tap('Send what you copied')
    await sleep(100)
    assert.deepEqual(await tab.calls('send_clipboard'), [{ device: 'pc' }])
    await tab.run(`fakeSession({ kind: 'send_clipboard', files: [], progress: null, state: { is: 'asking' } })`)
    await tab.title('Waiting for approval')
    await tab.run(`fakeSession({ kind: 'send_clipboard', files: [], progress: null, state: { is: 'done' } })`)
    await tab.title('Sent')
    await tab.says('on the clipboard of Studio PC')
  },
  async 'a whole folder is chosen and sent'(tab) {
    await tab.show({ name: 'folder', screen: { at: 'send' } })
    await tab.tap('A folder')
    await tab.title('Send 1 folder')
    await tab.says('312 files, 2.4 GB')
    await tab.says('2 things in it cannot be sent')
    await tab.tap('Someone else')
    await sleep(100)
    assert.deepEqual(await tab.calls('send'), [{ files: ['f'], to: { with: 'code' }, copies: 1 }])
  },
  async 'leaving the files forgets them'(tab) {
    await tab.show({ name: 'forget', make: `{ picked: ${PICKED} }` })
    await tab.tap('Back')
    await tab.title('Punch')
    assert.equal((await tab.calls('unpick')).length, 2)
  },
  async 'the back gesture forgets files and ends the check of a code'(tab) {
    await tab.show({ name: 'gesture', make: `{ picked: ${PICKED} }` })
    await tab.title('Send 2 files')
    await tab.run('history.back()')
    await tab.title('Punch')
    assert.equal((await tab.calls('unpick')).length, 2)
    await tab.tap('Send')
    await tab.title('Send')
    await tab.run('history.back()')
    await tab.tap('Receive')
    await tab.type('input', '7421k7mq2x')
    await tab.tap('Continue')
    await tab.title('Checking the code')
    await tab.run('history.back()')
    await tab.title('Punch')
    assert.equal((await tab.calls('stop')).length, 1)
    // Rust may still be busy with it.
    await tab.run(`fakeSession({ kind: 'open', peer: null, files: [], progress: null, state: { is: 'calling' } })`)
    await tab.says('Stopping')
  },
  async 'trying again asks about mobile data too'(tab) {
    const failed = `state: { is: 'failed', error: { code: 'offline', message: 'x' } }`
    await tab.show({ name: 'again', screen: { at: 'session', id: 's' }, make: `{ sessions: [session({ kind: 'send', ${failed} })], answers: { is_metered: true, retry: 's' } }` })
    await tab.tap('Try again')
    await tab.until('the question', `document.querySelector('[role=dialog]')`)
    assert.equal((await tab.calls('retry')).length, 0)
    await tab.tap('Use ')
    await sleep(100)
    assert.equal((await tab.calls('retry')).length, 1)
    // With a code, there is nothing to try again with.
    await tab.show({ name: 'code', screen: { at: 'session', id: 's' }, make: `{ sessions: [session({ kind: 'send', peer: null, ${failed} })] }` })
    assert.equal(await tab.run(`[...document.querySelectorAll('button')].some((it) => it.innerText.toLowerCase().includes('try again'))`), false)
  },
  async 'a relay is only offered if it helps, and the question decides'(tab) {
    const failed = `state: { is: 'failed', error: { code: 'no_direct_path', message: 'x' } }`
    const screen = { at: 'session', id: 's' }
    await tab.show({ name: 'theirs', screen, make: `{ sessions: [session({ kind: 'send', ${failed} })] }` })
    assert.equal(await tab.run(`document.body.innerText.toLowerCase().includes('use a relay')`), false)
    for (const answer of ['null', `'t'`]) {
      await tab.show({ name: 'once', screen, make: `{ sessions: [session({ kind: 'use_port', can_relay: true, ${failed} }), session({ id: 't' })], answers: { relay_once: ${answer} } }` })
      await tab.tap('Use a relay')
      await sleep(100)
      assert.deepEqual(await tab.calls('relay_once'), [{ id: 's' }])
      const stays = await tab.run(`document.body.innerText.toLowerCase().includes('use a relay')`)
      assert.equal(stays, answer === 'null')
    }
    // "Direct only" is still on, but not for this one.
    const trying = `kind: 'use_port', state: { is: 'trying' }`
    await tab.show({ name: 'only', screen, make: `{ only: true, sessions: [session({ ${trying} })] }` })
    await tab.says('nothing goes through a relay')
    await tab.show({ name: 'but', screen, make: `{ only: true, sessions: [session({ kind: 'use_port', can_relay: true, ${failed} }), session({ id: 't', ${trying} })], answers: { relay_once: 't' } }` })
    await tab.tap('Use a relay')
    await tab.says('uses an encrypted relay')
  },
  async 'everything starts at home'(tab) {
    await tab.show({ name: 'modes' })
    await tab.tap('Chat')
    await tab.title('Chat')
    await tab.tap('Studio PC')
    await sleep(100)
    assert.deepEqual(await tab.calls('chat'), [{ with: { with: 'device', id: 'pc' } }])
    await tab.show({ name: 'shell' })
    await tab.tap('Terminal')
    await tab.title('Terminal')
    // Only the computer that allows it can be tapped.
    await tab.until('the computer', `[...document.querySelectorAll('.item')].some((it) => it.tagName === 'BUTTON' && it.innerText.includes('Studio PC'))`)
    await tab.tap('Studio PC')
    await sleep(100)
    assert.deepEqual(await tab.calls('open_terminal'), [{ device: 'pc' }])
    await tab.show({ name: 'port' })
    await tab.tap('Ports')
    await tab.title('Ports')
    await tab.tap('Web server')
    await sleep(100)
    assert.equal((await tab.calls('use_port')).length, 1)
    await tab.show({ name: 'share', screen: { at: 'ports' }, make: `{ answers: { look: { permissions: [], ports: [] } } }` })
    await tab.type('input', '70000')
    await tab.says('A port is a number')
    // The tablet may not use ports of this phone, so it is not offered.
    assert(!(await tab.run('document.body.innerText')).includes('tablet'))
    await tab.type('input', '3000')
    await tab.tap('Share with a code')
    await sleep(100)
    assert.deepEqual(await tab.calls('share_port'), [{ share: { port: 3000, protocol: 'tcp', to: { with: 'code' } } }])
    await tab.show({ name: 'game', screen: { at: 'ports' } })
    await tab.run(`document.querySelector('input[value=udp]').click()`)
    await tab.says('need UDP')
    await tab.tap('Share with a code')
    await sleep(100)
    assert.equal((await tab.calls('share_port'))[0].share.protocol, 'udp')
  },
  async 'a code can be entered where the port or the chat is expected'(tab) {
    for (const [at, title] of [['ports', 'Ports'], ['chat', 'Chat']]) {
      await tab.show({ name: `code-${at}`, screen: { at } })
      await tab.tap('Have a code?')
      await tab.title('Enter a code')
      await tab.type('input', '7421K7MQ2X')
      await tab.tap('Continue')
      await sleep(100)
      assert.deepEqual(await tab.calls('open_code'), [{ code: '7421-K7M-Q2X' }], title)
    }
  },
  async 'staying reachable is offered after pairing, unless it is on'(tab) {
    const paired = `sessions: [session({ kind: 'pair', files: [], state: { is: 'done' } })]`
    const screen = { at: 'session', id: 's' }
    await tab.show({ name: 'offer', screen, make: `{ ${paired} }` })
    await tab.tap('Stay reachable')
    await tab.until('the switch', `document.querySelector('[role=switch]')?.getAttribute('aria-checked') === 'true'`)
    assert.deepEqual(await tab.calls('set_reach'), [{ on: true }])
    await tab.show({ name: 'on', screen, make: `{ ${paired}, answers: { reach: { on: true, limited: false } } }` })
    await tab.says('No more codes')
    await sleep(100)
    assert.equal(await tab.run(`!!document.querySelector('[role=switch]')`), false)
  },
  async 'a port that is opened often gets a name, and loses it again'(tab) {
    await tab.show({ name: 'keep', screen: { at: 'session', id: 's' }, make: `{ sessions: [session({ ${USED} })] }` })
    await tab.until('the port', `!!document.querySelector('.stack summary')`)
    await tab.run(`[...document.querySelectorAll('summary')].find((it) => it.innerText === 'Open it often?').click()`)
    await tab.says('Studio PC still decides each time')
    await tab.type('details input', 'Jellyfin')
    await tab.tap('Save')
    await tab.says('Saved as Jellyfin')
    assert.deepEqual(await tab.calls('save_port'), [{ id: 's', name: 'Jellyfin' }])
    await tab.tap('Remove from saved')
    await tab.says('Open it often?')
    assert.deepEqual(await tab.calls('forget_port'), [{ id: '3000-pc' }])
    await tab.show({ name: 'saved', screen: { at: 'ports' }, make: `{ saved: ${SAVED} }` })
    await tab.says('Jellyfin')
    // It is offered as well, but once is enough.
    assert(!(await tab.run('document.body.innerText')).includes('Web server'))
    await tab.tap('Jellyfin')
    await sleep(100)
    assert.deepEqual(await tab.calls('open_saved'), [{ id: '3000-pc' }])
    await tab.show({ name: 'gone', screen: { at: 'ports' }, make: `{ saved: ${SAVED}, answers: { devices: [] } }` })
    assert(!(await tab.run('document.body.innerText')).includes('Jellyfin'), 'its device is not paired any more')
  },
  async 'pictures without asking are a choice of their own, below files'(tab) {
    const show = (more: string) => tab.show({ name: 'unasked', screen: { at: 'device', id: 'pc' }, make: `{ answers: { devices: [{ ...devices[0], ${more} }] } }` })
    const flip = () => tab.run(`document.querySelector('[role=switch][aria-label^=Pictures]').click()`)
    await show('')
    await tab.says('Pictures and the like without asking')
    await flip()
    await sleep(100)
    // It opens a question, and shows nothing as on before that is answered.
    assert.deepEqual(await tab.calls('ask_unasked_files'), [{ device: 'pc' }])
    assert.equal(await tab.run(`document.querySelector('[role=switch][aria-label^=Pictures]').getAttribute('aria-checked')`), 'false')
    await show('unasked_files: true')
    await tab.says('except for what is below')
    await flip()
    await sleep(100)
    assert.deepEqual(await tab.calls('deny_unasked_files'), [{ device: 'pc' }])
    await show('permissions: []')
    await tab.says('Remove device')
    assert(!(await tab.run('document.body.innerText')).includes('without asking'))
  },
  async 'the shapes at home can be turned, and only a tap opens something'(tab) {
    await tab.show({ name: 'turn' })
    await sleep(1200)
    const { x, y } = await tab.run(`(() => { const it = document.querySelector('.send').getBoundingClientRect(); return { x: it.x + it.width / 2, y: it.y + it.height / 2 } })()`)
    const touch = (type: string, x: number, y: number) => tab.do('Input.dispatchMouseEvent', { type, x, y, button: 'left', buttons: type === 'mouseReleased' ? 0 : 1, clickCount: 1 })
    const turned = () => tab.run(`[...document.querySelectorAll('.start path')].filter((it) => it.hasAttribute('transform')).map((it) => Number(it.getAttribute('transform').slice(7, -1)))`)
    const before = await turned()
    await touch('mousePressed', x + 70, y)
    for (let step = 1; step <= 10; step += 1) await touch('mouseMoved', x + 70 * Math.cos(step / 8), y + 70 * Math.sin(step / 8))
    await sleep(60)
    const after = await turned()
    await touch('mouseReleased', x + 70 * Math.cos(1.25), y + 70 * Math.sin(1.25))
    // The other one turns as far, in the other direction.
    assert(after[0] - before[0] > 45, `${before} ${after}`)
    assert(Math.abs(after[0] - before[0] + after[1] - before[1]) < 1, `${before} ${after}`)
    await sleep(200)
    await tab.title('Punch')
    await touch('mousePressed', x, y)
    await touch('mouseReleased', x, y)
    await tab.title('Send')
  },
  async 'a device shows what works with it'(tab) {
    await tab.show({ name: 'device', screen: { at: 'device', id: 'pc' } })
    await tab.says('Web server')
    await tab.tap('Terminal')
    await sleep(100)
    assert.deepEqual(await tab.calls('open_terminal'), [{ device: 'pc' }])
    await tab.tap('Web server')
    await sleep(100)
    assert.equal((await tab.calls('use_port')).length, 1)
    // A computer that does not allow it says so, and the button does nothing.
    await tab.show({ name: 'strict', screen: { at: 'device', id: 'pc' }, make: `{ answers: { look: { permissions: [], ports: [] } } }` })
    await tab.says('does not let this phone open a terminal')
    assert.equal(await tab.run(`[...document.querySelectorAll('button')].find((it) => it.innerText.trim() === 'Terminal').disabled`), true)
  },
  async 'a port that is still stopping is no longer offered as open'(tab) {
    const port = `kind: 'use_port', files: [], progress: null, port: { port: 3000, protocol: 'tcp', name: 'Web server', local_port: 3000 }`
    await tab.show({ name: 'stopping', make: `{ sessions: [session({ ${port} })] }` })
    await tab.tap('Stop Port 3000')
    await tab.says('Stopping')
    // It can still be opened from there and stopped once more, but not used.
    await tab.tap('Open Port 3000')
    await tab.title('Stopping')
    await tab.says('Port 3000, Web server')
    assert(!(await tab.run('document.body.innerText')).includes('localhost'))
    await tab.tap('Stop')
    await tab.title('Punch')
    assert.equal((await tab.calls('stop')).length, 2)
    const row = (words: string) => tab.until(`a row that does nothing, ${words}`, `[...document.querySelectorAll('main button.item')].some((it) => it.disabled && it.innerText.includes('3000') && it.innerText.includes('${words}'))`)
    for (const list of ['Ports', 'Devices']) {
      await tab.tap(list)
      if (list === 'Devices') await tab.tap('Studio PC')
      await row('Stopping')
      if (list === 'Ports') await tab.run('history.back()')
    }
    // Once it is over, the same tap opens it again.
    await tab.run(`fakeSession({ ${port}, state: { is: 'stopped' } })`)
    await tab.tap('Web server')
    await sleep(100)
    assert.equal((await tab.calls('use_port')).length, 1)
    // One that could not be stopped is not shown as if it were.
    await tab.show({ name: 'unstopped', make: `{ sessions: [session({ ${port} })], answers: { stop: { throw: { code: 'other', message: 'no' } } } }` })
    await tab.tap('Stop')
    await tab.until('what went wrong', `document.querySelector('.trouble') && !document.body.innerText.includes('Stopping')`)
  },
  async 'the guide can be done, and is offered once'(tab) {
    await tab.run('localStorage.clear()').catch(() => {})
    await tab.show({ name: 'guide', make: '{ answers: { devices: [], history: [] } }' })
    await tab.tap('See how it works')
    for (const act of ['Push the wall', 'Type the code', 'Knock together', 'Let it in', 'Bring them together']) {
      await tab.tap(act)
      await tab.tap(act === 'Bring them together' ? 'Finished' : 'Continue')
    }
    await tab.title('Punch')
    assert(!(await tab.run('document.body.innerText')).includes('See how it works'))
    assert.deepEqual(await tab.calls('send'), [])
  },
  async 'files from another app open the send screen'(tab) {
    await tab.show({ name: 'shared' })
    await tab.run(`fakeEvent({ type: 'picked', files: ${PICKED.replaceAll('file(', '((name, size) => ({ name, size }))(')}, problems: [] })`)
    await tab.title('Send 2 files')
  },
  async 'what another device starts opens after a yes'(tab) {
    await tab.show({ name: 'began' })
    await tab.run(`fakeSession({ state: { is: 'question', id: 'q' } })`)
    await sleep(100)
    await tab.title('Punch')
    await tab.run('fakeSession({})')
    await tab.title('Receiving')
    // Over before the page hears of it.
    await tab.show({ name: 'quick' })
    await tab.run(`fakeSession({ state: { is: 'question', id: 'q' } }), fakeSession({ state: { is: 'declined' } })`)
    await sleep(100)
    await tab.title('Punch')
    const text = `kind: 'receive_clipboard', files: [], progress: null`
    await tab.run(`fakeSession({ id: 't', ${text}, state: { is: 'question', id: 'q' } })`)
    await sleep(100)
    await tab.run(`fakeSession({ id: 't', ${text}, state: { is: 'done' } })`)
    await tab.title('Ready to paste')
  },
  async 'the first message of a chat is there'(tab) {
    await tab.show({ name: 'message', screen: { at: 'session', id: 's' }, make: `{ sessions: [session({ kind: 'chat', files: [], progress: null })], answers: { messages: undefined } }` })
    await tab.run(`fakeEvent({ type: 'message', session: 's', message: { mine: false, text: 'the first one', time: '2026-06-15T10:00:00Z' } })`)
    await tab.says('the first one')
  },
  async 'names cannot write into the page'(tab) {
    const name = '<img src=x onerror=fakeErrors.push(1)>'
    await tab.show({ name: 'names', screen: { at: 'session', id: 's' }, make: over(`peer: { id: 'x', name: '${name}' }, files: [file('${name}', 5)]`) })
    await tab.says(name)
    assert.equal(await tab.run(`document.querySelectorAll('img').length`), 0)
  },
  async 'keys of a terminal'(tab) {
    await tab.show({ name: 'keys', page: 'terminal.html' })
    await tab.says('Studio PC')
    await tab.tap('Control')
    await tab.until('Ctrl', `document.querySelector('[aria-label=Control]').getAttribute('aria-pressed') === 'true'`)
    await tab.run(`document.querySelector('.xterm-helper-textarea').focus()`)
    await tab.do('Input.imeSetComposition', { text: 'c', selectionStart: 1, selectionEnd: 1 })
    await tab.tap('Up')
    await tab.run(`fakeOutput('\\x1b[?1h')`)
    await sleep(100)
    await tab.tap('Up')
    await tab.tap('Escape')
    await sleep(100)
    assert.deepEqual((await tab.calls('terminal_type')).map((it: { keys: string }) => it.keys), ['\x03', '\x1b[A', '\x1bOA', '\x1b'])
  },
  async 'a keyboard on the screen types into a terminal'(tab) {
    await tab.show({ name: 'type', page: 'terminal.html' })
    await tab.says('Studio PC')
    await tab.run(`document.querySelector('.xterm-helper-textarea').focus()`)
    const compose = (text: string) => tab.do('Input.imeSetComposition', { text, selectionStart: text.length, selectionEnd: text.length })
    for (const text of ['l', 'lz', 'l', 'ls']) await compose(text)
    await tab.do('Input.insertText', { text: 'ls ' })
    await tab.do('Input.dispatchKeyEvent', { type: 'keyDown', key: 'x', code: 'KeyX', windowsVirtualKeyCode: 88, text: 'x' })
    await tab.do('Input.dispatchKeyEvent', { type: 'keyUp', key: 'x', code: 'KeyX', windowsVirtualKeyCode: 88 })
    await tab.do('Input.dispatchKeyEvent', { type: 'keyDown', key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13, text: '\r' })
    await sleep(100)
    assert.equal((await tab.calls('terminal_type')).map((it: { keys: string }) => it.keys).join(''), 'lz\x7fs x\r')
  },
  // Each question is a connection, and the server refuses too many of them.
  async 'a device is never asked twice at the same time'(tab) {
    await tab.show({ name: 'once', screen: { at: 'devices' }, make: `{ answers: { look: { never: true } } }` })
    for (let left = 3; left > 0; left -= 1) {
      await tab.tap('Studio PC')
      await tab.until('the device', `document.querySelector('main h1').innerText.toLowerCase() === 'device'`)
      await sleep(100)
      await tab.run('history.back()')
      await tab.until('the list', `document.querySelector('main h1').innerText.toLowerCase() === 'devices'`)
    }
    assert.deepEqual(await tab.calls('look'), [{ device: 'pc' }])
  },
  // Android puts the focus on the first button by itself, if nothing has it.
  async 'typing never presses the button that ends a terminal'(tab) {
    await tab.show({ name: 'stop', page: 'terminal.html' })
    await tab.says('Studio PC')
    const key = async (key: string, code: string, number: number, text?: string, modifiers = 0) => {
      const it = { key, code, windowsVirtualKeyCode: number, modifiers }
      await tab.do('Input.dispatchKeyEvent', { type: 'keyDown', ...it, text })
      await tab.do('Input.dispatchKeyEvent', { type: 'keyUp', ...it })
    }
    const stop = `document.querySelector('.live button')`
    // Taken from the terminal, the focus comes back at once.
    await tab.until('the terminal', `document.querySelector('.xterm-helper-textarea')`)
    await tab.run(`document.querySelector('.xterm-helper-textarea').focus()`)
    await tab.run(`${stop}.focus()`)
    assert(await tab.run(`document.activeElement.matches('.xterm-helper-textarea')`), 'the terminal keeps the focus')
    for (const [name, code, number, text] of [[' ', 'Space', 32, ' '], ['Enter', 'Enter', 13, '\r'], ['l', 'KeyL', 76, 'l']] as const) {
      await tab.run(`document.activeElement.blur()`)
      await tab.run(`${stop}.focus()`)
      assert(await tab.run(`document.activeElement.matches('.xterm-helper-textarea')`), 'also from nowhere')
      await key(name, code, number, text)
    }
    // Nothing has the focus.
    await tab.run(`document.activeElement.blur()`)
    await key('s', 'KeyS', 83, 's')
    await sleep(100)
    assert.deepEqual(await tab.calls('terminal_close'), [])
    assert.equal((await tab.calls('terminal_type')).map((it: { keys: string }) => it.keys).join(''), ' \rls')
    // Somebody who goes there with the keyboard means it. 8 is Shift.
    await tab.run(`document.activeElement.blur()`)
    await key('Tab', 'Tab', 9, undefined, 8)
    assert(await tab.run(`document.activeElement === ${stop}`), 'Tab goes to the button')
    await key('Enter', 'Enter', 13, '\r')
    await sleep(100)
    assert.equal((await tab.calls('terminal_close')).length, 1)
  },
  async 'what is typed fast keeps its order'(tab) {
    await tab.show({ name: 'fast', page: 'terminal.html', make: '{ hold: true }' })
    await tab.says('Studio PC')
    await tab.until('the terminal', `document.querySelector('.xterm-helper-textarea')`)
    await tab.run(`document.querySelector('.xterm-helper-textarea').focus()`)
    const key = { key: 'a', code: 'KeyA', windowsVirtualKeyCode: 65, text: 'a' }
    await tab.do('Input.dispatchKeyEvent', { type: 'keyDown', ...key })
    await tab.do('Input.dispatchKeyEvent', { type: 'keyDown', ...key, key: 'b', text: 'b' })
    // The second one waits until Rust has the first.
    assert.equal((await tab.calls('terminal_type')).length, 1)
    await tab.run('fakeGo()')
    await sleep(150)
    assert.equal((await tab.calls('terminal_type')).map((it: { keys: string }) => it.keys).join(''), 'ab')
  },
  async 'fingers move the pointer of a computer, and click'(tab) {
    await tab.show({ name: 'pointer', page: 'pointer.html' })
    await tab.says('Studio PC')
    const box = await tab.run(`(() => { const it = document.querySelector('.pad').getBoundingClientRect(); return { x: it.x + it.width / 2, y: it.y + it.height / 2 } })()`)
    const mouse = (type: string, x = 0, y = 0) => tab.do('Input.dispatchMouseEvent', { type, x: box.x + x, y: box.y + y, button: 'left', buttons: type === 'mouseReleased' ? 0 : 1, clickCount: 1 })
    const acts = async () => (await tab.calls('pointer_act')).map((it: { action: object }) => it.action)
    await mouse('mousePressed')
    await mouse('mouseReleased')
    await sleep(100)
    assert.deepEqual(await acts(), [{ do: 'press', button: 'left' }, { do: 'release', button: 'left' }])
    assert.deepEqual(await tab.calls('pointer_feel'), [{ part: 'touchpad', what: 'press' }])
    await sleep(300)
    await mouse('mousePressed')
    for (const x of [10, 30, 60]) await mouse('mouseMoved', x)
    await mouse('mouseReleased', 60)
    await sleep(100)
    const moved = (await acts()).slice(2) as { do: string; x: number; y: number }[]
    assert(moved.length && moved.every((it) => it.do === 'move' && it.x > 0 && it.y === 0), JSON.stringify(moved))
    await tab.tap('Right')
    await tab.tap('Use the keyboard')
    await tab.until('the field', `document.activeElement.matches('input.field')`)
    await tab.do('Input.insertText', { text: 'hé' })
    await tab.tap('Tab')
    await sleep(100)
    assert.deepEqual((await acts()).slice(2 + moved.length), [
      { do: 'press', button: 'right' }, { do: 'release', button: 'right' }, { do: 'type', text: 'hé' }, { do: 'key', key: 'tab' },
    ])
  },
  async 'each part can be felt or not'(tab) {
    await tab.show({ name: 'vibration', screen: { at: 'settings' } })
    await tab.tap('Vibration')
    assert.deepEqual(await tab.calls('feel'), [{ part: 'animations', what: 'soft' }], 'a button gives way')
    await tab.says('Clicks and dragging')
    await tab.run('fakeCalls.length = 0')
    const flip = async (name: string, on: boolean) => {
      await tab.run(`document.querySelector('[role=switch][aria-label="${name}"]').click()`)
      await tab.until(name, `document.querySelector('[role=switch][aria-label="${name}"]:enabled')?.ariaChecked === '${on}'`)
    }
    await flip('Scrolling on the touchpad', false)
    assert.deepEqual(await tab.calls('change_settings'), [{ change: { haptics: { animations: true, touchpad: true, scrolling: false, remote: true } } }])
    assert.deepEqual(await tab.calls('feel'), [], 'it can be felt although it was turned off')
    // Two ticks this close become one, and a test is faster than a finger.
    await sleep(50)
    await flip('Scrolling on the touchpad', true)
    assert.deepEqual(await tab.calls('feel'), [{ part: 'scrolling', what: 'tick' }])
  },
  async 'keys for media connect with the first one'(tab) {
    await tab.show({ name: 'media', screen: { at: 'device', id: 'pc' } })
    await tab.tap('Remote')
    await tab.tap('Play or pause')
    await tab.tap('Louder')
    await sleep(100)
    assert.deepEqual(await tab.calls('open_media'), [{ device: 'pc' }])
    assert.deepEqual(await tab.calls('press_media'), [])
    await tab.run(`fakeSession({ id: 'm', kind: 'media', files: [], progress: null })`)
    await sleep(100)
    const pressed = async () => (await tab.calls('press_media')).map((it: { key: string }) => it.key)
    assert.deepEqual(await pressed(), ['play_pause', 'louder'])
    const felt = (await tab.calls('feel')).filter((it: { part: string }) => it.part === 'remote')
    assert.deepEqual(felt, [{ part: 'remote', what: 'press' }, { part: 'remote', what: 'press' }])
    // The ring around them can be turned, and only the ring.
    const ring = await tab.run(`(() => { const it = document.querySelector('.dial').getBoundingClientRect(); return { x: it.x + it.width / 2, y: it.y + it.height / 2, r: it.width * 0.455 } })()`)
    const turn = async (from: number, to: number, far = 1) => {
      const mouse = (type: string, angle: number) => tab.do('Input.dispatchMouseEvent', { type, x: ring.x + ring.r * far * Math.sin(angle), y: ring.y - ring.r * far * Math.cos(angle), button: 'left', buttons: type === 'mouseReleased' ? 0 : 1, clickCount: 1 })
      await mouse('mousePressed', from)
      for (const part of [0.25, 0.5, 0.75, 1]) await mouse('mouseMoved', from + (to - from) * part)
      await mouse('mouseReleased', to)
      await sleep(100)
    }
    await turn(0, 0.5)
    assert.deepEqual((await pressed()).slice(2), ['louder', 'louder', 'louder'])
    await turn(0, -0.35)
    assert.deepEqual((await pressed()).slice(5), ['quieter', 'quieter'])
    await turn(0.8, 1.2, 0.7)
    assert.equal((await pressed()).length, 7)
    await tab.run('history.back()')
    await sleep(200)
    assert.deepEqual(await tab.calls('stop'), [{ id: 'm' }])
  },
  async 'going back from a terminal asks first'(tab) {
    await tab.show({ name: 'leave', page: 'terminal.html' })
    await tab.says('Studio PC')
    await tab.run('history.back()')
    await tab.until('the question', `document.querySelector('[role=alertdialog]')`)
    await tab.tap('Stay')
    await tab.until('no question', `!document.querySelector('[role=alertdialog]')`)
    assert.equal((await tab.calls('terminal_close')).length, 0)
    await tab.run('history.back()')
    await tab.tap('End terminal')
    await sleep(100)
    assert.equal((await tab.calls('terminal_close')).length, 1)
  },
}

let failed = 0
try {
  if (args.part !== 'flows') await Promise.all([examineAll(), examineAll(), examineAll()])
  console.log(`${scenes.length} screens in ${looks.length} sizes, ${problems.length} problems`)
  const tab = await Tab.open()
  // With everything that moves, which is what most people see.
  tab.still = false
  for (const [name, flow] of args.part === 'screens' ? [] : Object.entries(flows)) {
    try {
      await flow(tab)
      const errors = await tab.run('fakeErrors')
      assert.deepEqual(errors, [])
      console.log(`ok: ${name}`)
    } catch (error) {
      failed++
      console.log(`not ok: ${name}: ${error}`)
    }
  }
} finally {
  await send('Browser.close').catch(() => {})
  server.close()
  await sleep(500)
  // The browser may still write there for a moment. It is only a temporary folder.
  try {
    rmSync(profile, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 })
  } catch {}
}
process.exit(problems.length || failed ? 1 : 0)
