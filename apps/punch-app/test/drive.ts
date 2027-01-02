// Drives the real app through the debugging port of its web view, with the
// `punch` command as the other device. Only debug builds have such a port.
//
//   Windows:  node test/drive.ts --app <punch-app.exe> --punch <punch.exe> --server ws://127.0.0.1:8080
//   Android:  node test/drive.ts --adb --punch <punch> --server ws://127.0.0.1:8080
//
// Android needs the app installed on one connected device. The server runs on
// this computer in both cases. Nothing here touches the folder ~/.punch.
import assert from 'node:assert/strict'
import { execFileSync, spawn, type ChildProcess } from 'node:child_process'
import { createHash, randomBytes } from 'node:crypto'
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:http'
import type { AddressInfo } from 'node:net'
import { tmpdir } from 'node:os'
import { dirname, join, resolve } from 'node:path'
import { parseArgs } from 'node:util'
import { phone, scan } from './phone.ts'
import { television } from './television.ts'
import { DATA, KEY, SIGNATURE, VERSION } from './update.ts'

const { values: args } = parseArgs({
  options: {
    app: { type: 'string' },
    adb: { type: 'boolean', default: false },
    punch: { type: 'string' },
    server: { type: 'string' },
    shots: { type: 'string' },
    // The camera sees a QR code that is not from Punch.
    camera: { type: 'boolean', default: false },
    // The camera sees this code. Only that is tested, with an app that was used.
    scan: { type: 'string' },
    // The emulator is a TV.
    television: { type: 'boolean', default: false },
    // The full version, for what the basic one cannot do.
    full: { type: 'string' },
  },
})
assert(args.punch && args.server && (args.app || args.adb), 'see the start of this file')
const server = args.server
// It runs in another folder.
const punch = resolve(args.punch)
const full = args.full && resolve(args.full)

const PORT = 9333
const PACKAGE = 'io.github.mannansaood.punch'
const work = mkdtempSync(join(tmpdir(), 'punch-drive-'))
const started: ChildProcess[] = []
const sleep = (time: number) => new Promise((done) => setTimeout(done, time))
const hash = (data: Buffer) => createHash('sha256').update(data).digest('hex')
const step = (text: string) => console.log(`- ${text}`)
/** Emulators go offline for a moment now and then. Then nothing was done yet. */
function adbRaw(...rest: string[]): Buffer {
  for (let left = 3; ; left -= 1)
    try {
      return execFileSync('adb', rest, { maxBuffer: 1 << 26 })
    } catch (error) {
      const { stdout, stderr } = error as { stdout?: Buffer; stderr?: Buffer }
      if (!left || !/device offline|no devices/.test(String(stderr)))
        throw new Error(`adb ${rest.join(' ')}: ${stdout} ${stderr}`)
      console.log('  the emulator was offline')
      execFileSync('adb', ['wait-for-device'], { timeout: 60_000 })
    }
}
const adb = (...rest: string[]) => adbRaw(...rest).toString()

async function until<T>(what: string, look: () => T | Promise<T>, time = 60_000): Promise<Exclude<NonNullable<T>, false>> {
  const end = Date.now() + time
  let last: unknown
  while (Date.now() < end) {
    try {
      const found = await look()
      if (found) return found as Exclude<NonNullable<T>, false>
    } catch (error) {
      last = error
    }
    await sleep(250)
  }
  throw new Error(`waited in vain for ${what}${last ? `: ${last}` : ''}`)
}

// ─── The pages of the app ───

type Target = { type: string; url: string; webSocketDebuggerUrl: string }

class Page {
  #socket: WebSocket
  #next = 1
  #open = new Map<number, { done: (answer: any) => void; failed: (error: Error) => void }>()

  private constructor(socket: WebSocket) {
    this.#socket = socket
    socket.onmessage = ({ data }) => {
      const answer = JSON.parse(String(data))
      this.#open.get(answer.id)?.done(answer)
      this.#open.delete(answer.id)
    }
    // The page or the app ended.
    socket.onclose = () => {
      for (const { failed } of this.#open.values()) failed(new Error('the page is gone'))
      this.#open.clear()
    }
  }

  static async at(path: string): Promise<Page> {
    const target = await until(`the page ${path}`, async () => {
      const all: Target[] = await (await fetch(`http://127.0.0.1:${PORT}/json`)).json()
      return all.find((it) => it.type === 'page' && new URL(it.url).pathname === path)
    })
    return Page.of(target)
  }

  static async of(target: Target): Promise<Page> {
    const socket = new WebSocket(target.webSocketDebuggerUrl)
    await new Promise((done, failed) => {
      socket.onopen = done
      socket.onerror = failed
    })
    return new Page(socket)
  }

  static async exists(path: string) {
    const all: Target[] = await (await fetch(`http://127.0.0.1:${PORT}/json`)).json()
    return all.some((it) => it.type === 'page' && new URL(it.url).pathname === path)
  }

  async run(expression: string): Promise<any> {
    const id = this.#next++
    const answer = await new Promise<any>((done, failed) => {
      if (this.#socket.readyState !== WebSocket.OPEN) return failed(new Error('the page is gone'))
      this.#open.set(id, { done, failed })
      // Some wait for an answer on the screen, and an emulator takes its time.
      setTimeout(() => failed(new Error(`no answer to ${expression}`)), 120_000).unref()
      const params = { expression, awaitPromise: true, returnByValue: true }
      this.#socket.send(JSON.stringify({ id, method: 'Runtime.evaluate', params }))
    })
    const { result, exceptionDetails } = answer.result
    if (exceptionDetails) throw new Error(JSON.stringify(exceptionDetails.exception ?? exceptionDetails))
    return result.value
  }

  /** Runs in every page that opens from now on, before anything of the page. */
  early(source: string) {
    for (const [method, params] of [['Page.enable', {}], ['Page.addScriptToEvaluateOnNewDocument', { source }]] as const)
      this.#socket.send(JSON.stringify({ id: this.#next++, method, params }))
  }

  /** Calls Rust like a script in this page could. */
  invoke(command: string, args: object = {}, secret = 'window.punchPage ?? ""') {
    const headers = `{ headers: { 'punch-page': ${secret} } }`
    return this.run(`window.__TAURI_INTERNALS__.invoke(${JSON.stringify(command)}, ${JSON.stringify(args)}, ${headers})`)
  }

  refused(command: string, args: object = {}, secret?: string) {
    return assert.rejects(this.invoke(command, args, secret), /not allowed|may not|does not exist|not found/i, command)
  }

  close() {
    this.#socket.close()
  }
}

// ─── The other device ───

/** Runs `punch` and collects what it says. */
const command = (home: string, ...rest: string[]) => program(home, punch, '--server', server, ...rest)
/** The command has no clipboard, but this example of the core has one. */
const clipboard = (home: string, ...rest: string[]) => program(home, join(dirname(punch), 'examples', 'clipboard'), server, ...rest)
/** Sees the screen of a paired phone, like the desktop app. */
const seeing = (home: string, ...rest: string[]) => program(home, join(dirname(punch), 'examples', 'phone'), server, 'see', ...rest)
/** A TV with Google Cast that only counts what it gets. */
const pretendedTv = (...rest: string[]) => program('tv', join(dirname(punch), 'examples', 'pretended_tv'), ...rest)
/** Looks for TVs through paired devices, like the desktop app. */
const farTv = (home: string) => program(home, join(dirname(punch), 'examples', 'far_tv'), server)
const serve = (...rest: string[]) => void started.push(spawn('adb', ['shell', ...rest], { stdio: 'ignore' }))
function program(home: string, file: string, ...rest: string[]) {
  const child = spawn(file, rest, {
    cwd: work,
    env: { ...process.env, PUNCH_HOME: join(work, home), PUNCH_KEY_STORE: 'file' },
  })
  started.push(child)
  const it = { child, said: '', ended: undefined as number | null | undefined }
  child.stdout.on('data', (data) => (it.said += data))
  child.stderr.on('data', (data) => (it.said += data))
  child.on('exit', (code) => (it.ended = code))
  return it
}

// ─── Android ───

type Box = [left: number, top: number, right: number, bottom: number]
const place = (nodes: string[], text: string) =>
  nodes
    .find((it) => new RegExp(`(text|content-desc)="${text}"`, 'i').test(it) && it.includes('enabled="true"'))
    ?.match(/bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"/)?.slice(1).map(Number) as Box | undefined
const touch = ([left, top, right, bottom]: Box) =>
  adb('shell', 'input', 'tap', String((left + right) / 2), String((top + bottom) / 2))

let waited = false
/** What is on the screen of Android now. */
function nodes(): string[] {
  adb('shell', 'uiautomator', 'dump', '/sdcard/window.xml')
  const all: string[] = adb('shell', 'cat', '/sdcard/window.xml').match(/<node[^>]*>/g) ?? []
  // A slow emulator needs longer than Android allows for the first start of an
  // app, and then a dialog of Android covers it. Once is fine. Twice is a fault
  // of the app: the dialog stays, and the test fails.
  const slow = all.find((it) => /text="[^"]*isn(.|&[^;]+;)t responding"/.test(it))
  const wait = slow && place(all, 'Wait')
  if (!slow) return all
  if (waited || !wait) throw new Error(`Android says: ${slow.match(/text="([^"]*)"/)![1]}`)
  waited = true
  console.log('  Android said that something is not responding, and was told to wait')
  touch(wait)
  return []
}

/** Taps something that Android shows, like a finger. */
async function tap(text: string) {
  touch(await until(`the button ${text}`, () => place(nodes(), text)))
}

function shot(name: string) {
  if (!args.shots || !args.adb) return
  mkdirSync(args.shots, { recursive: true })
  const png = adbRaw('exec-out', 'screencap', '-p')
  writeFileSync(join(args.shots, `${name}.png`), png)
}

async function open(byIcon = true) {
  if (args.adb) {
    adb('reverse', `tcp:${new URL(server).port}`, `tcp:${new URL(server).port}`)
    const icon = ['-a', 'android.intent.action.MAIN', '-c', 'android.intent.category.LAUNCHER']
    adb('shell', 'am', 'start', '-W', '-n', `${PACKAGE}/.MainActivity`, ...(byIcon ? icon : []))
    await until('the web view', () => {
      const id = adb('shell', 'pidof', PACKAGE).trim()
      adb('forward', `tcp:${PORT}`, `localabstract:webview_devtools_remote_${id}`)
      return fetch(`http://127.0.0.1:${PORT}/json`).then((it) => it.ok)
    }, 120_000)
    return
  }
  const child = spawn(args.app!, [], {
    env: {
      ...process.env,
      PUNCH_HOME: join(work, 'app'),
      PUNCH_KEY_STORE: 'file',
      // Its own profile, so that the port works although another app runs.
      PUNCH_TEST_WEBVIEW: join(work, 'webview'),
      PUNCH_TEST_PORT: String(PORT),
      PUNCH_TEST_UPDATES: `http://127.0.0.1:${(releases.address() as AddressInfo).port}/latest.json`,
      PUNCH_TEST_UPDATE_KEY: KEY,
    },
    stdio: 'inherit',
  })
  started.push(child)
}

/** Stands in for the releases on GitHub. */
const newer = { version: '0.9.0', data: DATA, downloads: 0 }
const releases = createServer((request, response) => {
  if (request.url === '/file') {
    newer.downloads += 1
    return void response.end(newer.data)
  }
  const one = { url: `http://${request.headers.host}/file`, signature: SIGNATURE }
  response.end(JSON.stringify({ version: newer.version, notes: '<b>Not shown</b>', platforms: { 'windows-x86_64': one, 'linux-x86_64': one, 'darwin-aarch64': one } }))
})

async function updates(page: Page) {
  step('looks for an update only when asked, and installs none without a yes and the right signature')
  const known = async () => (({ updates, newer }) => ({ updates, newer }))(await page.invoke('desktop'))
  assert.deepEqual(await known(), { updates: 'works', newer: null })
  for (const command of ['check', 'download', 'install', 'download_and_install']) await page.refused(`plugin:updater|${command}`)
  const look = async (version: string, reply?: string) => {
    newer.version = version
    const looking = page.invoke('update').catch((error) => String(error.message ?? error))
    if (reply) await answer(reply)
    return looking
  }
  assert.deepEqual(await look('0.9.0'), { is: 'newest' })
  assert.match(await look('9.0.0-get.it.from.example.org'), /does not understand/)
  assert.deepEqual(await known(), { updates: 'works', newer: null })
  // An old file with a new number.
  assert.match(await look('3.0.0', 'Install'), /does not have the signature of Punch/)
  newer.data = 'tesT'
  assert.match(await look(VERSION, 'Install'), /does not have the signature of Punch/)
  newer.data = DATA
  // The signature is right, but the file is no installer. So this goes as far
  // as it can without replacing anything.
  assert.match(await look(VERSION, 'Install'), /could not be installed/)
  assert.equal(newer.downloads, 3)
  assert.deepEqual(await known(), { updates: 'works', newer: VERSION })
  assert.deepEqual(await look(VERSION, 'Not now'), { is: 'kept' })
  assert.deepEqual(await known(), { updates: 'works', newer: null })
  assert.equal(newer.downloads, 3)
  // A page cannot ask again and again.
  assert.match(await look(VERSION), /you said no a moment ago/)
  await page.invoke('overview')
}

/** Answers the open question the way a person does. */
async function answer(yes: string) {
  if (args.adb) {
    await until('the dialog', () => nodes().join().toLowerCase().includes(yes.toLowerCase()))
    shot('question')
    await tap(yes)
    return
  }
  const page = await Page.at('/question.html')
  await until('its scripts', () => page.run(`!!window.__TAURI_INTERNALS__`))
  // Only the main page may start anything, and only this one may answer.
  await page.refused('overview')
  await page.refused('terminal_start', { ticket: '', columns: 80, rows: 24, channel: 0 })
  // The window may be behind others on a test computer.
  await page.run(`window.dispatchEvent(new Event('focus'))`)
  // The title is there once Rust has told what the question is.
  await until('the title with the focus', async () => (await page.run(`document.activeElement?.tagName`)) === 'H1')
  await until('the button', () =>
    page.run(`(() => {
      const button = [...document.querySelectorAll('button')].find((it) => it.textContent === ${JSON.stringify(yes)})
      if (!button || button.ariaDisabled === 'true') return false
      button.click()
      return true
    })()`),
  )
  page.close()
  await until('the end of the question', async () => !(await Page.exists('/question.html')))
}

/** The page that Android shows, whichever it is. */
async function attach() {
  return until('a page', async () => {
    const all: Target[] = await (await fetch(`http://127.0.0.1:${PORT}/json`)).json()
    // Not by its path: a page that goes away just now would never come back.
    for (const it of all.filter((it) => it.type === 'page' && it.url.startsWith('http'))) {
      const page = await Page.of(it)
      if (await page.run(`document.visibilityState === 'visible' && !!window.punchPage && !!document.querySelector('main h1')`).catch(() => false)) return page
      page.close()
    }
  })
}
const pages = async (): Promise<number> =>
  (await (await fetch(`http://127.0.0.1:${PORT}/json`)).json()).filter((it: Target) => it.type === 'page').length

const keep = (name: string, png: Buffer) => {
  if (!args.shots) return
  mkdirSync(args.shots, { recursive: true })
  writeFileSync(join(args.shots, `${name}.png`), png)
}
const becomeFull = () => {
  assert(full, '--full is missing')
  adb('install', '-r', full)
}
const tools = { PACKAGE, work, adb, until, step, shot, keep, tap, answer, command, clipboard, seeing, pretendedTv, becomeFull, open, attach, pages }

async function main() {
  if (args.scan) return scan(tools, args.scan)
  if (args.television) return television({ ...tools, server, nodes, farTv, serve })
  await new Promise<void>((done) => releases.listen(0, '127.0.0.1', done))
  await open()
  const page = await Page.at('/index.html').catch(() => Page.at('/'))

  step('the page shows something, and Rust answers it')
  const there = args.adb ? `!!document.querySelector('main h1')` : `!!document.getElementById('title')`
  await until('the first page', () => page.run(there))
  const before = await page.invoke('settings')
  assert.equal(typeof before.saved_in, 'string')
  const here = await page.invoke('this_device')
  assert.equal(here.can_host, !args.adb && here.can_host)
  if (args.adb) assert.equal(before.saved_in, 'Downloads/Punch')
  shot('main')

  step('the main page can neither approve anything nor type into a terminal')
  await page.refused('answer', { reply: { yes: true, chosen: [] } })
  await page.refused('question')
  await page.refused('terminal_type', { ticket: '', keys: 'x' })
  await page.refused('allow', {})
  for (const command of ['loadSecret', 'ask', 'unlock', 'deliver', 'folders'])
    await page.refused(`plugin:bridge|${command}`)
  await page.refused('plugin:webview|create_webview_window', { options: { label: 'question-1' } })
  await page.refused('plugin:event|emit', { event: 'x' })
  // Pretending to be another page.
  for (const path of ['/terminal.html', '/question.html']) {
    await page.run(`history.replaceState(null, '', ${JSON.stringify(path)})`)
    await page.refused('answer', { reply: { yes: true, chosen: [] } })
    await page.refused('terminal_start', { ticket: '', columns: 80, rows: 24, channel: 0 })
  }
  await page.run(`history.replaceState(null, '', '/index.html')`)
  await page.invoke('overview')

  step('nothing is loaded from the network, and no script can be added')
  assert.equal(await page.run(`fetch('https://example.com').then(() => 'loaded', () => 'blocked')`), 'blocked')
  const added = `(() => { const it = document.createElement('script'); it.textContent = 'window.added = 1'; document.head.append(it); return window.added ?? 0 })()`
  assert.equal(await page.run(added), 0)

  if (args.adb) {
    step('a page that is gone, or has another address, cannot ask for anything')
    await page.refused('overview', {}, '""')
    const old = JSON.stringify(await page.run('window.punchPage'))
    const entries = await page.run('history.length')
    await page.run(`location.href = '/terminal.html'`).catch(() => {})
    await until('the page of a terminal', () => page.run(`document.title !== '' && location.pathname === '/terminal.html' && !!window.punchPage`))
    await page.refused('overview')
    await page.run(`history.pushState(null, '', '/index.html')`)
    await page.refused('overview')
    await page.refused('overview', {}, old)
    await page.refused('listen', { channel: '__CHANNEL__:1' })
    const terminal = JSON.stringify(await page.run('window.punchPage'))
    // The page of a terminal adds an entry by itself, as soon as it has started.
    await until('the terminal', () => page.run(`!!document.querySelector('main h1')`))
    await page.run(`history.go(${entries} - history.length)`)
    await until('the main page', () => page.run(`!!document.querySelector('main h1') && !!window.punchPage`))
    await page.refused('overview', {}, terminal)
    await page.refused('overview', {}, old)
    await page.invoke('overview')
  }

  step('another server needs a person')
  const changing = page.invoke('change_settings', { change: { server } })
  await answer('Change')
  assert.equal(await changing, true)
  assert.equal((await page.invoke('settings')).server, server)

  if (!args.adb) await updates(page)

  step('receives a file with a code, after a person accepts it')
  const sent = randomBytes(3_000_000)
  mkdirSync(join(work, 'out'))
  writeFileSync(join(work, 'out', 'from command.bin'), sent)
  const sender = command('one', 'send', join(work, 'out', 'from command.bin'))
  const code = await until('a code', () => sender.said.match(/\b[0-9]{4}-?[0-9A-Z]{3}-?[0-9A-Z]{3}\b/)?.[0])
  const receiving = await page.invoke('open_code', { code })
  const state = async (id: string) => {
    const all = await page.invoke('overview')
    return all.sessions.find((it: any) => it.id === id)
  }
  await until('the question', async () => (await state(receiving)).state.is === 'question')
  await answer('Accept')
  const received = await until('the file', async () => {
    const it = await state(receiving)
    assert.notEqual(it.state.is, 'failed', JSON.stringify(it.state))
    return it.state.is === 'done' && it
  })
  assert.equal(received.saved.length, 1)
  step(`  received over: ${received.connection}`)
  shot('received')
  const name: string = received.saved[0]
  let arrived: Buffer
  if (args.adb) {
    adb('pull', `/sdcard/Download/Punch/${name}`, join(work, 'pulled'))
    arrived = readFileSync(join(work, 'pulled'))
  } else {
    arrived = readFileSync(join(before.saved_in, name))
    rmSync(join(before.saved_in, name))
  }
  assert.equal(hash(arrived), hash(sent))

  step('declines a file, and nothing arrives')
  const second = command('one', 'send', join(work, 'out', 'from command.bin'))
  const other = await until('a code', () => second.said.match(/\b[0-9]{4}-?[0-9A-Z]{3}-?[0-9A-Z]{3}\b/)?.[0])
  const declining = await page.invoke('open_code', { code: other })
  await until('the question', async () => (await state(declining)).state.is === 'question')
  await answer('Decline')
  await until('the end', async () => ['declined', 'done', 'stopped'].includes((await state(declining)).state.is))
  assert.deepEqual((await state(declining)).saved, [])

  if (args.adb) {
    step('sends a file that another app shared')
    const share = randomBytes(2_000_000)
    writeFileSync(join(work, 'shared.bin'), share)
    adb('push', join(work, 'shared.bin'), '/sdcard/Download/shared.bin')
    const volume = 'content://media/external/file'
    adb('shell', 'content', 'call', '--uri', 'content://media', '--method', 'scan_volume', '--arg', 'external_primary')
    const row = await until('the shared file', () =>
      adb('shell', `content query --uri ${volume} --projection _id --where "_display_name='shared.bin'"`).match(/_id=(\d+)/),
    )
    adb('shell', 'am', 'start', '-W', '-n', `${PACKAGE}/.MainActivity`, '-a', 'android.intent.action.SEND',
      // This command only gives access to the address in `-d`. Apps give it to all of them.
      '-d', `${volume}/${row[1]}`, '-t', 'application/octet-stream',
      '--eu', 'android.intent.extra.STREAM', `${volume}/${row[1]}`, '--grant-read-uri-permission')
    const picked = await until('the file in the app', async () => (await page.invoke('overview')).picked[0])
    assert.equal(picked.file.size, share.length)
    shot('shared')
    const sending = await page.invoke('send', { files: [picked.id], to: { with: 'code' }, copies: 1 })
    const own = await until('a code', async () => (await state(sending)).state.code)
    const receiver = command('two', 'receive', own, '--dest', join(work, 'in'))
    mkdirSync(join(work, 'in'), { recursive: true })
    receiver.child.stdin!.write('yes\n')
    await until('the end', async () => (await state(sending)).state.is === 'done')
    await until('the end of the command', () => receiver.ended === 0)
    assert.equal(hash(readFileSync(join(work, 'in', readdirSync(join(work, 'in'))[0]!))), hash(share))
  }

  step('the history has what happened')
  const history = await page.invoke('history')
  assert(history.some((it: any) => it.kind === 'receive' && it.outcome === 'done'))
  page.close()

  if (args.adb) {
    step('works again after a new start, with the same key')
    adb('shell', 'am', 'force-stop', PACKAGE)
    await sleep(1000)
    await open()
    const again = await Page.at('/index.html').catch(() => Page.at('/'))
    await until('the main page', () => again.run(`!!document.querySelector('main h1') && !!window.punchPage`))
    assert.deepEqual(await again.invoke('this_device'), here)
    assert.equal((await again.invoke('settings')).server, server)
    assert((await again.invoke('history')).some((it: any) => it.kind === 'send'))
    again.close()

    await phone(tools, args.camera)
  }
}

try {
  await main()
  console.log('All of it works.')
} catch (error) {
  console.error(error)
  try {
    shot('failed')
  } catch (error) {
    console.error(`no picture: ${error}`)
  }
  const pages = await fetch(`http://127.0.0.1:${PORT}/json`).then((it) => it.json(), () => [])
  for (const it of pages) console.error(`page: ${it.type} ${it.url} ${it.title}`)
  for (const it of started) console.error(`${it.spawnfile}: ${it.exitCode ?? 'still runs'}`)
  if (process.platform === 'win32')
    console.error(execFileSync('tasklist', { encoding: 'utf8' }).match(/^.*(webview|punch).*$/gim)?.join('\n'))
  process.exitCode = 1
} finally {
  for (const it of started) it.kill()
  await sleep(1000)
  try {
    if (existsSync(work)) rmSync(work, { recursive: true, force: true, maxRetries: 5, retryDelay: 500 })
  } catch (error) {
    console.error(`some files stay in ${work}: ${error}`)
  }
}
// Connections to the app may still be open.
process.exit()
