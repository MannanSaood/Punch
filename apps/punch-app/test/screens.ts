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
import { file, install, pixel, session, world, type World } from './world.ts'

const { values: args } = parseArgs({ options: { shots: { type: 'string' }, only: { type: 'string', default: '' } } })
const at = (path: string) => fileURLToPath(new URL(path, import.meta.url))
if (args.shots) mkdirSync(args.shots, { recursive: true })

// ─── The pages, as the app serves them ───

const TYPES: Record<string, string> = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.woff': 'font/woff' }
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

// ─── What every page has to keep. Runs in the page ───

function helpers() {
  const shown = (it: Element) => it.checkVisibility({ visibilityProperty: true }) && !it.closest('[aria-hidden=true]')
  const name = (it: Element) =>
    (it.getAttribute('aria-label') ??
      it.getAttribute('aria-labelledby')?.split(' ').map((id) => document.getElementById(id)?.textContent).join(' ') ??
      ((it as HTMLInputElement).labels?.[0]?.textContent || it.textContent) ?? '').trim().replace(/\s+/g, ' ')
  const press = (text: string) => {
    const all = [...document.querySelectorAll<HTMLElement>('button, label, input')].filter(shown)
    const it = all.find((one) => name(one) === text) ?? all.find((one) => name(one).startsWith(text))
    if (!it) throw new Error(`no control "${text}" in: ${all.map(name).join(' | ')}`)
    it.focus()
    it.click()
  }

  const parse = (color: string) => {
    const [r = 0, g = 0, b = 0, a = 1] = (color.match(/[\d.]+/g) ?? []).map(Number)
    return [r, g, b, a] as const
  }
  type Color = readonly [number, number, number, number]
  const over = (top: Color, under: Color): Color => {
    const mix = (index: 0 | 1 | 2) => top[index] * top[3] + under[index] * (1 - top[3])
    return [mix(0), mix(1), mix(2), 1]
  }
  const light = ([r, g, b]: Color) => {
    const part = (it: number) => ((it /= 255) <= 0.04045 ? it / 12.92 : ((it + 0.055) / 1.055) ** 2.4)
    return 0.2126 * part(r) + 0.7152 * part(g) + 0.0722 * part(b)
  }
  const ground = (it: Element | null): Color => {
    if (!it) return [8, 8, 8, 1]
    const own = parse(getComputedStyle(it).backgroundColor)
    return own[3] === 1 ? own : over(own, ground(it.parentElement))
  }
  const contrast = (it: Element) => {
    const under = ground(it)
    const [a, b] = [light(over(parse(getComputedStyle(it).color), under)), light(under)]
    return (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05)
  }

  function check(page: string): string[] {
    const wrong: string[] = []
    const titles = [...document.querySelectorAll('h1')].filter(shown)
    if (titles.length !== 1 || !titles[0]!.textContent!.trim()) wrong.push(`${titles.length} titles`)
    const wide = document.documentElement
    if (wide.scrollWidth > innerWidth) wrong.push(`the page is ${wide.scrollWidth} wide in ${innerWidth}`)
    for (const box of document.querySelectorAll('#page, .sheet, .active, .nav, .host'))
      if (box.scrollWidth > box.clientWidth + 1) wrong.push(`${box.className} is ${box.scrollWidth} wide in ${box.clientWidth}`)
    for (const it of document.querySelectorAll<HTMLElement>('button, input, select, a, [tabindex="0"]')) {
      if (!shown(it) || it.closest('.xterm')) continue
      if (!name(it)) wrong.push(`no name: ${it.outerHTML.slice(0, 120)}`)
      const box = (it.closest('label') ?? it).getBoundingClientRect()
      if (box.height < 31.5 && !it.matches('.switch')) wrong.push(`only ${box.height} high: ${name(it)}`)
      if (box.left < -1 || box.right > innerWidth + 1) wrong.push(`outside: ${name(it)}`)
      if (/onclick|javascript:|https?:/.test(it.outerHTML)) wrong.push(`a link: ${name(it)}`)
    }
    const text = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT)
    const rem = parseFloat(getComputedStyle(document.documentElement).fontSize) / 16
    while (text.nextNode()) {
      const said = text.currentNode.textContent!.trim()
      const it = text.currentNode.parentElement!
      if (!said || !shown(it) || it.closest('.xterm, script, style, .sr')) continue
      const style = getComputedStyle(it)
      const height = parseFloat(style.fontSize)
      if (/undefined|NaN|\[object|\bnull\b/.test(said)) wrong.push(`broken text: ${said}`)
      if (/[\u2013\u2014\u202e\u200b]/.test(said)) wrong.push(`a character that must not be there: ${said}`)
      if (height < 12.9 * rem) wrong.push(`${height}px text: ${said}`)
      const least = it.closest(':disabled') ? 3 : 4.5
      if (contrast(it) < least) wrong.push(`contrast ${contrast(it).toFixed(2)}: ${said}`)
      if (style.fontFamily.startsWith('Cinzel')) {
        if (it.closest('.name, .big-code, .code')) wrong.push(`a name in Cinzel: ${said}`)
        if (!it.closest('button') && height < 19.9 * rem) wrong.push(`small Cinzel: ${said}`)
      }
      const box = it.getBoundingClientRect()
      if (box.right > innerWidth + 1) wrong.push(`text outside: ${said}`)
    }
    if (page === 'index' && document.activeElement === document.body) wrong.push('nothing has the focus')
    return wrong
  }
  Object.assign(window, { press, check, nameOf: name })
}

// ─── The scenes ───

type Scene = { name: string; page?: string; set?: (all: World) => void; open?: string[] }
const invoice = file('invoice.pdf')
const [trick, long] = [file('photo\u202egpj.exe', 900, { risk: 'high', disguised: true }), file(`${'a very long name of a file '.repeat(8)}.tar.gz`, 5e9)]
const one = (change: Partial<T.Session>) => (all: World) => all.overview.sessions.push(session(change))
const over = (code: T.ProblemCode, message: string, change: Partial<T.Session> = {}) =>
  one({ files: [invoice], state: { is: 'failed', error: { code, message } }, ...change })
const show = (change: Partial<T.Session>) => (all: World) => {
  // Over sessions are not under "Active now", so the page is opened by starting it.
  all.answers.open_code = 's1'
  one(change)(all)
}
const start = ['press("Receive")']
const hosted = session({ id: 'h', kind: 'hosted_terminal', peer: { id: 'd2', name: 'work-laptop' }, connection: 'direct' })
const progress = { done: 960_000, total: 2_400_000 }
const web: T.Port = { port: 3000, protocol: 'tcp', name: 'Web', local_port: null }

const scenes: Scene[] = [
  { name: 'home' },
  { name: 'home-first', set: (all) => { all.history = []; all.devices = [] } },
  { name: 'home-offline', set: (all) => { all.overview.online = false } },
  { name: 'home-arrived', set: one({ kind: 'receive', files: [invoice], saved: ['invoice.pdf'], state: { is: 'done' } }) },
  { name: 'home-dragging', open: ['emit({ type: "dragging", over: true })'] },
  { name: 'home-problem', open: ['emit({ type: "picked", files: [], problems: [{ code: "other", message: "a folder cannot be sent" }] })'] },
  { name: 'home-question', open: ['emit({ type: "question", question: { id: "q" } })'] },
  { name: 'home-wrong-code', set: (all) => { all.answers.open_code = { code: 'invalid_code', message: 'a code looks like 1234-ABC-DEF' } }, open: start },
  { name: 'send', set: (all) => { all.overview.picked = [{ id: 'f1', file: invoice }, { id: 'f2', file: trick }, { id: 'f3', file: long }] } },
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
  { name: 'receive-no-direct', set: show({ kind: 'open', state: { is: 'failed', error: { code: 'no_direct_path', message: 'no direct connection was possible' } } }), open: start },
  { name: 'devices', open: ['press("Devices")'] },
  { name: 'devices-none', set: (all) => { all.devices = [] }, open: ['press("Devices")'] },
  { name: 'device-phone', open: ['press("Devices")', 'press("Pixel")'] },
  { name: 'device-computer', open: ['press("Devices")', 'press("work-laptop")'] },
  { name: 'device-unattended', set: (all) => { all.devices[1]!.unattended_until = new Date(Date.now() + 8e7).toISOString(); all.here.hosting = false }, open: ['press("Devices")', 'press("work-laptop")'] },
  { name: 'device-away', open: ['press("Devices")', 'press("Studio")'] },
  { name: 'pair', open: ['press("Devices")', 'press("Pair a device")'] },
  { name: 'pair-code', set: show({ kind: 'pair', state: { is: 'code', code: '7421-K7M-Q2X' } }), open: start },
  { name: 'pair-question', set: show({ kind: 'pair', state: { is: 'question', id: 'q' } }), open: start },
  { name: 'pair-done', set: show({ kind: 'pair', peer: pixel, state: { is: 'done' } }), open: start },
  { name: 'pair-declined', set: show({ kind: 'pair', state: { is: 'declined' } }), open: start },
  { name: 'ports', open: ['press("Ports")'] },
  { name: 'ports-none', set: (all) => { all.services = []; all.devices = [] }, open: ['press("Ports")', 'press("Share this port")'] },
  { name: 'ports-not-allowed', set: (all) => { all.answers.share_port = { code: 'needs_permission', message: 'x' } }, open: ['press("Ports")', 'press("node.exe")', 'press("Pixel")', 'press("Share this port")'] },
  { name: 'port-shared', set: show({ kind: 'share_port', port: web, peer: pixel, streams: 2 }), open: start },
  { name: 'port-used', set: show({ kind: 'use_port', port: { ...web, local_port: 3001 }, peer: pixel, connection: 'direct' }), open: start },
  { name: 'terminal', open: ['press("Terminal")'] },
  { name: 'watch', set: one(hosted), open: ['press("Watch")'] },
  { name: 'watch-taken', set: (all) => { one(hosted)(all); all.desktop.shortcut = 'taken' } },
  { name: 'chat', set: (all) => { one({ id: 'c', kind: 'chat', peer: pixel, connection: 'direct' })(all); all.messages.c = [{ mine: true, text: 'Hello <b>you</b>', time: hosted.since }, { mine: false, text: 'w'.repeat(300), time: hosted.since }] }, open: ['press("Chat")'] },
  { name: 'chat-none', open: ['press("Chat")'] },
  { name: 'chat-code', set: show({ kind: 'chat', state: { is: 'code', code: '7421-K7M-Q2X' } }), open: start },
  { name: 'history', open: ['press("History")'] },
  { name: 'history-none', set: (all) => { all.history = [] }, open: ['press("History")'] },
  { name: 'settings', open: ['press("Settings")'] },
  { name: 'settings-limits', set: (all) => { all.desktop = { tray: false, autostart: true, shortcut: 'taken' }; all.here.can_host = all.here.hosting = false }, open: ['press("Settings")'] },
  { name: 'network', open: ['press("Settings")', 'press("Check this network")'] },
  { name: 'active', set: (all) => { for (const it of [{ files: [invoice], progress, peer: pixel }, { kind: 'share_port', port: web }, { files: [long], state: { is: 'code', code: '7421-K7M-Q2X' } }] as Partial<T.Session>[]) one({ ...it, id: String(all.overview.sessions.length) })(all) } },
  { name: 'question', page: 'question' },
  { name: 'question-terminal', page: 'question', set: (all) => { all.sheet = { ...all.sheet, title: 'work-laptop wants to control this computer', warning: 'Full access. This account can become Administrator, so the device could control everything on this computer.', lines: ['It ends after 10 minutes without use, or 60 minutes in total. You can stop it at any time.'], yes: 'Allow this session', careful: true } } },
  { name: 'question-words', page: 'question', set: (all) => { all.sheet = { ...all.sheet, title: 'Compare these words', words: ['anchor', 'violet', 'harbor', 'copper'], lines: ['Both devices must show the same words in the same order.'], yes: 'They are the same', no: 'They are different', careful: true } } },
  { name: 'question-choices', page: 'question', set: (all) => { all.sheet = { ...all.sheet, title: `What may ${'M'.repeat(60)} do here?`, choices: [{ text: 'Files', detail: 'You accept each time.', chosen: true, careful: false }, { text: 'Terminal', detail: 'Full access to your account.\nYou are asked every time.', chosen: false, careful: true }], yes: 'Allow' } } },
  { name: 'question-gone', page: 'question', set: (all) => { all.answers.question = { code: 'too_late', message: 'this question is over' } } },
  { name: 'sign', page: 'sign' },
  { name: 'sign-taken', page: 'sign', set: (all) => { all.sign.shortcut = 'taken'; all.sign.controls.push({ name: 'x'.repeat(64), since: hosted.since }) } },
]

const SIZES: Record<string, [width: number, height: number, text: number][]> = {
  index: [[1120, 740, 100], [480, 400, 100], [1120, 740, 200], [480, 400, 200]],
  question: [[560, 640, 100], [400, 360, 100], [560, 640, 200], [400, 360, 200]],
  sign: [[400, 150, 100], [400, 150, 200]],
}

async function enter(browser: Browser, scene: Scene, text = 100) {
  const all = world()
  scene.set?.(all)
  const script = `(${install})(${JSON.stringify(all)});(${helpers})();localStorage.setItem('punch-text-size', ${text});
    window.go = (id) => { const it = world.overview.sessions.find((one) => one.id === id); emit({ type: 'session', session: { ...it, state: { is: 'calling' } } }); return new Promise((done) => setTimeout(() => { press('Sending'); emit({ type: 'session', session: it }); done() }, 50)) }`
  await browser.open(`${address}/${scene.page ?? 'index'}.html`, script)
  await browser.until(scene.page ? 'document.querySelector("h1, [role=alert]")' : 'document.getElementById("title") && window.world')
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
      const near = it.closest('label.row, .choice') ?? it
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
    await tabTo(browser, 'Anyone with a code')
    await browser.key('ArrowDown')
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
    await tabTo(browser, 'Can open ports')
    await browser.key(' ')
    await browser.until('calls.some(([it]) => it === "ask_permissions")')
    assert.equal(await browser.run('document.activeElement.getAttribute("aria-checked")'), 'false')
    await browser.run('press("Can start a chat")')
    await browser.until('calls.some(([it]) => it === "deny")')
    const said = (await calls(browser)).filter(([it]) => it !== 'look')
    assert.deepEqual(said, [['ask_permissions', { device: 'd1', wanted: ['ports'] }], ['deny', { device: 'd1', permission: 'chat' }]])
    await browser.key('Escape')
    await browser.until(title('Devices'))
  }],
  ['stop whoever controls this computer', one(hosted), async (browser) => {
    await browser.until('document.querySelector(".host")')
    await tabTo(browser, 'Stop the terminal')
    await browser.key('Enter')
    await browser.until('calls.some(([it]) => it === "stop")')
    await browser.run('emit({ type: "session", session: { ...world.overview.sessions[0], state: { is: "stopped" }, ended: new Date().toISOString() } })')
    await browser.until('!document.querySelector(".host")')
    assert.match(await browser.run('document.querySelector(".toast").textContent'), /work-laptop no longer controls/)
    assert.notEqual(await browser.run('document.activeElement.tagName'), 'BODY')
  }],
  ['F6 goes around the parts', one({ files: [invoice], progress }), async (browser) => {
    const seen = new Set<string>()
    for (let index = 0; index < 3; index += 1) {
      await browser.key('F6')
      seen.add(await browser.run('document.activeElement.closest("[data-part]").className.split(" ")[0]'))
    }
    assert.deepEqual([...seen].sort(), ['active', 'nav', 'page'])
  }],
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
    await browser.run(`${yes}.click()`)
    assert.deepEqual(await calls(browser), [])
    await browser.until(`${yes}.ariaDisabled === 'false'`)
    // Another window came to the front, and this one again.
    await browser.run('dispatchEvent(new Event("blur")); dispatchEvent(new Event("focus"))')
    await browser.until(`${yes}.ariaDisabled === 'true'`, 300)
    await browser.run(`${yes}.click()`)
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
    await enter(browser, { name, set, page })
    await work(browser)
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
