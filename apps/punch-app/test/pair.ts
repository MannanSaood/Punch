// Two real desktop apps on this computer do with each other whatever Punch can
// do: pair, permissions, files, ports, chat, a terminal, and everything that
// stops one. All of it through their own pages, like a person. Windows only,
// because only its web view can be driven, and only a debug build.
//
//   node --experimental-strip-types test/pair.ts --app <punch-app.exe> --server ws://127.0.0.1:8080 [--shots <folder>]
//
// With --tv <the test program of punch-tv> --file <for the pictures>, it only
// pairs them, and then one shows something on a TV near the other.
//
// It uses folders of its own. It turns "Start Punch when I log in" on and off
// again, but only if this account has no such entry.
import assert from 'node:assert/strict'
import { execFileSync, spawn, type ChildProcess } from 'node:child_process'
import { mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs'
import { randomBytes } from 'node:crypto'
import { createServer } from 'node:http'
import type { AddressInfo } from 'node:net'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { parseArgs } from 'node:util'
import { Browser } from './browser.ts'
import { drawn } from './drawn.ts'
import { helpers } from './in-page.ts'

const { values: args } = parseArgs({ options: { app: { type: 'string' }, server: { type: 'string' }, shots: { type: 'string' }, tv: { type: 'string' }, file: { type: 'string' } } })
assert(process.platform === 'win32' && args.app && args.server, 'see the start of this file')
if (args.shots) mkdirSync(args.shots, { recursive: true })
const program = resolve(args.app)
const work = mkdtempSync(join(tmpdir(), 'punch-pair-'))
const started: ChildProcess[] = []
const began = Date.now()
const step = (text: string) => console.log(`${((Date.now() - began) / 1000).toFixed(0).padStart(4)} s  ${text}`)
const sleep = (time: number) => new Promise((done) => setTimeout(done, time))
const script = fileURLToPath(new URL('windows.ps1', import.meta.url))
const shell = (id: number, what: string) => ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', script, '-do', what, '-id', String(id)]
const windows = (id: number, what: string) => execFileSync('powershell', shell(id, what), { encoding: 'utf8' })

async function until<T>(what: string, look: () => T | Promise<T>, time = 30_000): Promise<Exclude<NonNullable<T>, false>> {
  const end = Date.now() + time
  let last: unknown
  for (;;) {
    try {
      const found = await look()
      if (found) return found as Exclude<NonNullable<T>, false>
      last = undefined
    } catch (error) {
      last = error
    }
    if (Date.now() > end) throw new Error(`waited in vain for ${what}${last ? `: ${last}` : ''}`)
    await sleep(100)
  }
}

class Side {
  main!: Browser
  child!: ChildProcess
  readonly saved: string
  name: string
  port: number
  more: Record<string, string> = {}

  constructor(name: string, port: number) {
    this.name = name
    this.port = port
    this.saved = join(work, name, 'saved')
    mkdirSync(this.saved, { recursive: true })
  }

  async start(...rest: string[]) {
    const home = join(work, this.name, 'home')
    mkdirSync(home, { recursive: true })
    writeFileSync(join(home, 'app.json'), JSON.stringify({ server: args.server, folder: this.saved }))
    this.child = this.launch(...rest)
    this.main = await this.page('/index.html', '/')
    await this.see('Send')
  }

  launch(...rest: string[]) {
    const child = spawn(program, rest, {
      env: {
        ...process.env, ...this.more, PUNCH_HOME: join(work, this.name, 'home'), PUNCH_KEY_STORE: 'file', PUNCH_TEST_TWICE: '1',
        PUNCH_TEST_WEBVIEW: join(work, this.name, 'webview'), PUNCH_TEST_PORT: String(this.port),
      },
      stdio: 'inherit',
    })
    started.push(child)
    return child
  }

  async page(...paths: string[]) {
    const page = await until(`${paths[0]} of ${this.name}`, async () => {
      for (const path of paths) {
        const found = await Browser.attach(this.port, path)
        if (found) return found
      }
      return undefined
    })
    // Also after it was loaded once more, as the first page of an app may be.
    const script = `(${helpers})()`
    await page.call('Page.addScriptToEvaluateOnNewDocument', { source: script })
    await until('a page that is ready', () => page.run('document.readyState === "complete"'))
    await page.run(script)
    return page
  }

  has = async (path: string) => (await Browser.pages(this.port)).some((it) => new URL(it.url).pathname === path)
  text = () => this.main.run('document.body.innerText') as Promise<string>
  see = (text: string, time?: number) =>
    until(`"${text}" at ${this.name}`, async () => (await this.text()).toLowerCase().includes(text.toLowerCase()), time).catch(async (error) => {
      throw new Error(`${error.message}. It shows: ${(await this.text()).replace(/\s+/g, ' ')}`)
    })
  press = (text: string) => until(`${text} at ${this.name}`, () => this.main.run(`press(${JSON.stringify(text)}); true`), 15_000)
  /** Who gets it. Pressed again, it would not be chosen any more. */
  choose = (device: string) =>
    until(`${device} as the one who gets it`, () =>
      this.main.run(`(() => { const on = [...document.querySelectorAll('input:checked')].some((it) => it.value.length > 9); if (!on) press(${JSON.stringify(device)}); return on })()`))
  async go(section: string) {
    // These are on Home, and not at the side.
    if (['Chat', 'Ports', 'Terminal'].includes(section)) await this.press('Home')
    await this.press(section)
  }

  /** Types into the field that has the focus or the id. */
  async type(id: string, text: string) {
    await until(id, () => this.main.run(`(() => { const it = document.getElementById(${JSON.stringify(id)}); it.focus(); it.select(); return document.activeElement === it })()`))
    await this.main.type(text)
  }

  /** The question that is open, and the answer of a person. */
  async asked(title: RegExp, answer: string, look?: (page: Browser) => Promise<void>) {
    const page = await this.page('/question.html')
    await until('the question', () => page.run('!!document.querySelector("h1")'))
    assert.match(await page.run('document.querySelector("h1").textContent'), title)
    await look?.(page)
    await this.shot(page, `question-${answer}`)
    await page.run('dispatchEvent(new Event("focus"))')
    // The window closes at once, so the click has to come after this was told.
    await until(answer, () =>
      page.run(`(() => { const it = [...document.querySelectorAll('button')].find((one) => one.textContent === ${JSON.stringify(answer)}); if (!it || it.ariaDisabled === 'true') return false; setTimeout(() => it.click(), 300); return true })()`))
    page.close()
    await until('the end of the question', async () => !(await this.has('/question.html')))
  }

  async shot(page: Browser, name: string) {
    if (!args.shots) return
    const picture = await page.picture().catch(() => undefined)
    if (picture) writeFileSync(join(args.shots, `real-${this.name}-${name}.png`), picture)
  }

  /** Main window, question and sign, as Windows sees them. */
  windows = () => windows(this.child.pid!, 'list').trim().split(/\r?\n/)
}

const [desk, laptop] = [new Side('Desk', 9341), new Side('Laptop', 9342)]
const words = (into: string[]) => async (page: Browser) => {
  into.push(await page.run('[...document.querySelectorAll(".words li")].map((it) => it.textContent).join(" ")'))
}
/** Turns on everything that the question offers. */
const all = (page: Browser) => page.run('document.querySelectorAll("input[type=checkbox]:not(:checked)").forEach((it) => it.click())')

const TV = '127.0.0.1:18009'
const RUN = 'HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run'
function entry() {
  try {
    return execFileSync('reg', ['query', RUN, '/v', 'Punch'], { encoding: 'utf8', stdio: 'pipe' })
  } catch {
    return ''
  }
}

/** Only the laptop knows where the TV is. */
async function showOnTv() {
  step('a screen goes to a TV near the other device')
  let said = ''
  const fake = spawn(resolve(args.tv!), ['a_tv_to_try', '--ignored', '--nocapture'], {
    env: { ...process.env, PUNCH_TEST_TV: TV, PUNCH_TEST_FILE: resolve(args.file!), PUNCH_TEST_LOSES: '3' },
  })
  started.push(fake)
  for (const it of [fake.stdout, fake.stderr]) it.on('data', (text) => (said += text))
  await desk.go('Devices')
  await desk.press('Show on a TV')
  const tv = await desk.page('/tv.html')
  const see = (text: string) => until(text, async () => (await tv.run('document.body.innerText')).includes(text))
  await see('Show on a TV')
  await tv.run(drawn)
  await see('Through Laptop')
  await desk.shot(tv, 'tv-far')
  // A page may only make a sound after somebody touched it.
  await tv.call('Runtime.evaluate', { expression: 'press("Test TV")', userGesture: true })
  await see('Somebody in its network')
  await tv.call('Runtime.evaluate', { expression: 'press("Show anyway")', userGesture: true })
  await see('Shows your screen')
  step('it is shown')
  await sleep(12_000)
  await see('Shows your screen')
  await tv.run('press("Stop")')
  await until('the TV to hear it', async () => said.includes('test result'))
  console.log(said)
  assert(said.includes('STOP'), 'the TV goes on')
  const [, pictures, sounds] = said.match(/(\d+) pictures, (\d+) of sound/)!
  assert(Number(pictures) > 250 && Number(sounds) > 250, 'too much is missing')

  step('without the permission, the TV is gone')
  await laptop.main.run(`__TAURI_INTERNALS__.invoke('devices').then(([it]) => __TAURI_INTERNALS__.invoke('deny', { device: it.id, permission: 'tv' }))`)
  await until('the end of it', async () => !(await tv.run('document.body.innerText')).includes('Test TV'), 60_000)
}

async function main() {
  if (args.tv) laptop.more.PUNCH_TEST_TV = TV
  mkdirSync(join(work, 'out'))
  const sent = { 'invoice.pdf': randomBytes(3_000_000), 'notes for you.txt': randomBytes(40_000) }
  const paths = Object.entries(sent).map(([name, data]) => {
    writeFileSync(join(work, 'out', name), data)
    return join(work, 'out', name)
  })

  const trip = join(work, 'out', 'trip')
  mkdirSync(join(trip, 'photos', 'nothing'), { recursive: true })
  const inside = { 'plan.txt': randomBytes(900), 'photos/sea.jpg': randomBytes(2_500_000) }
  for (const [name, data] of Object.entries(inside)) writeFileSync(join(trip, name), data)

  step('two apps start, one of them with files from the menu of the file manager')
  await Promise.all([desk.start('--send', ...paths, trip), laptop.start('--send', paths[0]!)])
  await desk.see('notes for you.txt')
  await desk.see('2 files, 2.5 MB')
  // Nobody is paired yet, so nobody asked the server.
  assert(!(await desk.text()).includes('You are offline'))
  await laptop.see('invoice.pdf')

  step('each gets a name')
  for (const side of [desk, laptop]) {
    await side.go('Settings')
    await side.type('own-name', side.name)
    await side.press('Save')
    await side.see('Name saved.')
  }

  step('they pair, and both show the same words')
  await desk.go('Devices')
  await desk.press('Pair a device')
  await desk.press('Show a code')
  const code = await until('the code', () => desk.main.run('document.querySelector(".big-code span")?.textContent'))
  assert(await desk.main.run(`!!document.querySelector("svg.qr path")?.getAttribute("d")`))
  await laptop.go('Home')
  await laptop.type('code', code.toLowerCase())
  await laptop.press('Receive')
  const shown: string[] = []
  await Promise.all([desk.asked(/^Does .* show the same words/, 'They match', words(shown)), laptop.asked(/^Does .* show the same words/, 'They match', words(shown))])
  assert.equal(shown[0], shown[1])
  assert(shown[0]!.split(' ').length >= 4, shown[0])
  await Promise.all([desk.asked(/^What may Laptop do/, 'Save', all), laptop.asked(/^What may Desk do/, 'Save', all)])
  await Promise.all([desk.see('Laptop is paired'), laptop.see('Desk is paired')])
  assert(!(await desk.text()).includes(code) && !(await laptop.text()).includes(code), 'the code is gone')

  if (args.tv) return showOnTv()

  step('sends two files and a folder to the paired device')
  await desk.go('Home')
  await desk.press('Choose who gets this')
  await desk.choose('Laptop')
  await desk.press('Send')
  await laptop.asked(/^Desk sends you 3 files and folders/, 'Accept')
  await desk.see('unchanged')
  await laptop.go('Home')
  await laptop.see('Just arrived')
  for (const [name, data] of Object.entries(sent)) assert(readFileSync(join(laptop.saved, name)).equals(data), name)
  for (const [name, data] of Object.entries(inside)) assert(readFileSync(join(laptop.saved, 'trip', name)).equals(data), name)
  assert.deepEqual(readdirSync(join(laptop.saved, 'trip', 'photos')).sort(), ['nothing', 'sea.jpg'])
  assert.equal(readdirSync(laptop.saved).length, 3)

  step('sends with a code, and the other side declines')
  await laptop.press('Choose who gets this')
  await laptop.press('Make a code')
  const second = await until('the code', () => laptop.main.run('document.querySelector(".big-code span")?.textContent'))
  await desk.go('Home')
  await desk.type('code', second)
  await desk.press('Receive')
  await desk.asked(/sends you a file/, 'Decline')
  await desk.see('Declined')
  await laptop.see('Declined')
  assert.deepEqual(readdirSync(desk.saved), [])

  step('closing a question with the cross means no')
  await laptop.press('Close')
  await laptop.go('Chat')
  await laptop.press('Start a chat')
  await until('the question', () => desk.has('/question.html'))
  await until('its window', () => desk.windows().includes('Punch asks you|True'))
  windows(desk.child.pid!, 'close-question')
  await until('the end of the question', async () => !(await desk.has('/question.html')))
  await laptop.see('Declined')

  step('they chat, once the pause after a refusal is over')
  await laptop.press('Start a chat')
  await laptop.see('refused a moment ago')
  await until('a question', async () => {
    if (await desk.has('/question.html')) return true
    await laptop.press('Start a chat').catch(() => {})
    await sleep(2500)
  }, 90_000)
  await desk.asked(/^Laptop wants to chat/, 'Accept')
  const hello = 'Hello <b>there</b>, ' + 'x'.repeat(200)
  await until('the field', () => laptop.main.run(`(() => { const it = document.querySelector('[aria-label=Message]'); it?.focus(); return !!it })()`))
  await laptop.main.type(hello)
  await laptop.main.key('Enter')
  await desk.go('Chat')
  await desk.see(hello)
  await desk.press('Leave the chat')
  await laptop.see('This chat is over')

  if (!process.env.CI) step('  skipped: text for the clipboard, because this computer has one that somebody uses')
  else {
    step('text goes to the clipboard, but only after a yes')
    const copy = (text: string) => execFileSync('powershell', ['-NoProfile', '-Command', `Set-Clipboard -Value '${text}'`])
    const copied = () => execFileSync('powershell', ['-NoProfile', '-Command', 'Get-Clipboard -Raw'], { encoding: 'utf8' }).trim()
    copy('a secret from Desk')
    await desk.go('Devices')
    await desk.press('Laptop')
    await desk.press('Send clipboard')
    await until('the question', () => laptop.has('/question.html'))
    copy('something else')
    await laptop.asked(/^Desk sends you text to paste/, 'Put on clipboard', async (page) => {
      assert(!(await page.run('document.body.innerText')).includes('secret'))
    })
    await desk.see('on the clipboard of Laptop')
    assert.equal(copied(), 'a secret from Desk')

    step('the shortcut for it belongs to one program at a time')
    await desk.go('Devices')
    await desk.press('Laptop')
    await desk.press('More about this device')
    await desk.press('Send my clipboard here')
    await desk.asked(/^Send your clipboard to Laptop with a shortcut/, 'Turn on')
    await desk.see('Works from any program')
    await until('that it is on', () => desk.main.run('[...document.querySelectorAll(".switch")].at(-1).ariaChecked === "true"'))
    await laptop.go('Devices')
    await laptop.press('Desk')
    await laptop.press('More about this device')
    await laptop.press('Send my clipboard here')
    await laptop.asked(/^Send your clipboard to Desk with a shortcut/, 'Turn on')
    await laptop.see('Another program uses')
    await laptop.press('Send my clipboard here')
    copy('with the shortcut')
    windows(0, 'press-clipboard')
    await until('the question', () => laptop.has('/question.html'))
    copy('something else')
    await laptop.asked(/^Desk sends you text to paste/, 'Put on clipboard')
    await until('the text', () => copied() === 'with the shortcut')
  }

  step('a shared port works, and stops when it is stopped')
  const web = createServer((_, response) => void response.end('from the other computer'))
  await new Promise<void>((done) => web.listen(0, '127.0.0.1', done))
  await desk.go('Ports')
  await desk.type('port', String((web.address() as AddressInfo).port))
  await desk.choose('Laptop')
  await desk.press('Share this port')
  await desk.see('nothing else')
  await laptop.go('Ports')
  await laptop.press('Open port')
  const address = await until('the address', async () => (await laptop.text()).match(/localhost:\d+/)?.[0])
  assert.equal(await (await fetch(`http://${address}`)).text(), 'from the other computer')
  await laptop.see('went through it')
  await desk.see('went through it')
  await laptop.press('Open it often?')
  await laptop.type('keep', 'My site')
  await laptop.press('Save')
  await laptop.see('under Ports')
  await laptop.shot(laptop.main, 'port-saved')
  await laptop.press('Stop')
  await laptop.see('You stopped it')

  step('one click opens it again, at the same address')
  await laptop.go('Ports')
  await laptop.press('Open My site')
  await laptop.see(address)
  assert.equal(await (await fetch(`http://${address}`)).text(), 'from the other computer')
  await desk.press('Stop sharing')
  await until('the end of the port', () => fetch(`http://${address}`, { signal: AbortSignal.timeout(1000) }).then(() => false, () => true))
  web.close()

  step('a terminal needs hosting to be on, and a person')
  await desk.go('Settings')
  const hosting = 'Paired devices may ask for a terminal here'
  assert(!(await desk.text()).includes('Not possible while Punch runs as Administrator'), 'run this as a normal user')
  await desk.press(hosting)
  await desk.asked(/^Let paired devices ask/, 'Turn on')
  await until('hosting', () => desk.main.run(`document.querySelectorAll('.settings')[2].querySelector('.switch').ariaChecked === 'true'`))
  const other = spawn('powershell', shell(0, 'take'), { stdio: ['ignore', 'pipe', 'inherit'] })
  started.push(other)
  await new Promise<void>((done) => other.stdout!.on('data', (it) => String(it).includes('taken') && done()))
  const terminal = async () => {
    await laptop.go('Terminal')
    await laptop.press('Ask Desk for a terminal')
    await desk.asked(/^Laptop wants to control this computer/, 'Allow this once')
    const page = await laptop.page('/terminal.html')
    await desk.see('controls this computer')
    return page
  }
  // The server lets one address connect about 20 times a minute, and here both
  // devices have the same one.
  await sleep(40_000)
  let page = await terminal()

  step('the person here is told that another program has the shortcut, and when it is free again')
  await desk.see('Ctrl+Alt+K is used by another program')
  other.kill()
  await until('the shortcut', async () => !(await desk.text()).includes('used by another program'))

  step('what is typed there is seen here')
  await until('the shell', async () => (await page.run('document.querySelector(".xterm-rows")?.textContent')).includes('>'))
  await page.run('document.querySelector(".xterm-helper-textarea").focus()')
  await page.type('echo pun^ch%OS%')
  await page.key('Enter')
  await page.key('F6')
  assert.equal(await page.run('document.activeElement.textContent'), 'End', 'the keyboard gets out')
  await page.key('F6')
  assert.match(await page.run('document.activeElement.className'), /xterm/)
  await desk.press('Watch')
  await until('the output', async () => /punchWindows_NT|pun.*%OS%/.test(await desk.main.run('document.querySelector(".xterm-rows")?.textContent')))
  await desk.shot(desk.main, 'watch')

  step('no sign while the window of Punch is in front, also when somebody types in it')
  if (windows(desk.child.pid!, 'front').trim() === 'True') {
    await desk.main.run('document.querySelector("nav button").focus()')
    await until('no sign', async () => !(await desk.has('/sign.html')))
    await sleep(1500)
    assert(!(await desk.has('/sign.html')))
  } else step('  skipped: Windows did not let the window come to the front')

  step('the window closes to the tray, and the sign takes its place')
  windows(desk.child.pid!, 'close')
  let sign = await desk.page('/sign.html')
  await until('the name', async () => (await sign.run('document.body.innerText')).includes('Laptop'))
  await until('only the sign', () => desk.windows().join() === 'Someone controls this computer|True')
  await desk.shot(sign, 'sign')
  windows(desk.child.pid!, 'close-sign')
  await sleep(700)
  assert.deepEqual(desk.windows(), ['Someone controls this computer|True'], 'it cannot be closed')
  windows(desk.child.pid!, 'hide-sign')
  await until('the sign again', () => desk.windows().join() === 'Someone controls this computer|True')
  sign = await desk.page('/sign.html')
  await sign.run('press("Stop")')
  await until('the end', async () => !(await desk.has('/sign.html')))
  await until('the end there', async () => /stopped/.test(await page.run('document.body.innerText')))
  page.close()

  step('the shortcut stops the next one, from any program')
  page = await terminal()
  await sleep(700)
  windows(0, 'press')
  await until('the end there', async () => /stopped/.test(await page.run('document.body.innerText')))
  page.close()
  await until('no sign', async () => !(await desk.has('/sign.html')))

  step('turning a permission off needs no question, and counts at once')
  await desk.go('Devices')
  await desk.press('Laptop')
  await desk.press('Open a terminal here')
  await until('it is off', () => desk.main.run('[...document.querySelectorAll(".switch")].find((it) => document.getElementById(it.getAttribute("aria-labelledby")).innerText === "Open a terminal here").ariaChecked === "false"'))
  await laptop.main.run('dispatchEvent(new Event("focus"))')
  await laptop.see('Does not allow this')

  step('starts with the system only when it is turned on')
  if (entry()) step('  skipped: this account has such an entry')
  else {
    await desk.go('Settings')
    // Without a key, nothing looks for updates, and Punch says so.
    const { pubkey } = JSON.parse(readFileSync(new URL('../src-tauri/tauri.conf.json', import.meta.url), 'utf8')).plugins.updater
    await desk.see(pubkey ? 'Look for updates' : 'It cannot look for updates yet')
    const press = () => desk.press('Start Punch when I log in')
    try {
      await press()
      await until('the entry', () => entry().includes(`"${program}" --hidden`))
      await press()
      await until('no entry', () => !entry())
    } finally {
      if (entry()) execFileSync('reg', ['delete', RUN, '/v', 'Punch', '/f'])
    }
  }

  step('the history has it, and can be cleared')
  await desk.go('History')
  for (const text of ['3 items', 'Sent to Laptop', 'Terminal on this computer', 'Used by Laptop']) await desk.see(text)
  await desk.shot(desk.main, 'history')
  await desk.press('Clear history')
  await desk.asked(/^Clear the history/, 'Clear history')
  await desk.see('Nothing here yet')

  step('a picture of a chosen device comes without a question')
  await laptop.go('Devices')
  await laptop.press('Desk')
  await laptop.press('More about this device')
  await laptop.press('Save its pictures and the like')
  await laptop.asked(/^Save pictures and the like from Desk without asking/, 'Do not ask')
  await laptop.see('except for pictures and the like')
  await laptop.shot(laptop.main, 'unasked')
  const picture = join(work, 'out', 'sunset.jpg')
  writeFileSync(picture, 'a picture')
  desk.child.kill()
  await sleep(1500)
  await desk.start('--send', picture)
  await desk.choose('Laptop')
  await desk.press('Send')
  await desk.see('unchanged')
  assert(!(await laptop.has('/question.html')))
  await laptop.go('Home')
  await laptop.see('Nobody was asked')
  assert.equal(readFileSync(join(laptop.saved, 'sunset.jpg'), 'utf8'), 'a picture')

  step('one code for several people brings files, in a folder with their name')
  const report = join(work, 'out', 'report.txt')
  writeFileSync(report, 'my report')
  laptop.child.kill()
  await sleep(1500)
  await laptop.start('--send', report)
  await desk.go('Home')
  await desk.press('From several people?')
  const enter = async (host: Side, guest: Side, name: string, go: string) => {
    const code = await until('the code', () => host.main.run('document.querySelector(".big-code span")?.textContent'))
    await guest.go('Home')
    await guest.type('code', code)
    await guest.press('Receive')
    await guest.see('Your name tells them who you are')
    await until('the field', () => guest.main.run(`(() => { const it = document.querySelector('[aria-label="Your name"]'); it?.focus(); return document.activeElement === it })()`))
    await guest.main.type(name)
    await guest.press(go)
  }
  await enter(desk, laptop, 'Ann', 'Send')
  const unproven = async (page: Browser) => assert.match(await page.run('document.body.innerText'), /not a paired device/)
  await desk.asked(/^\u201cAnn\u201d sends you a file/, 'Accept', unproven)
  await laptop.see('unchanged')
  await desk.see('Ann')
  await desk.shot(desk.main, 'collected')
  assert.equal(readFileSync(join(desk.saved, 'Ann', 'report.txt'), 'utf8'), 'my report')
  await desk.press('Close the code')
  await desk.see('Files from 1 person')

  step('the same files go to several people with one code')
  laptop.child.kill()
  await sleep(1500)
  await laptop.start('--send', report)
  await laptop.press('For several people')
  await enter(laptop, desk, 'Bo', 'Ask for the files')
  await laptop.asked(/^Send your file to \u201cBo\u201d\?/, 'Send', unproven)
  await desk.asked(/sends you a file/, 'Accept')
  await desk.see('unchanged')
  assert.equal(readFileSync(join(desk.saved, 'report.txt'), 'utf8'), 'my report')
  await laptop.press('Close the code')
  await laptop.see('Sent to 1 person')

  step('removing a device ends it for both')
  await desk.go('Devices')
  await desk.press('Laptop')
  await desk.press('More about this device')
  await desk.press('Remove device')
  await desk.asked(/^Remove Laptop/, 'Remove device')
  await desk.see('No paired devices yet')

  for (const side of [desk, laptop]) assert.deepEqual(side.main.problems, [], side.name)

  step('starts without a window when the system starts it')
  laptop.child.kill()
  await sleep(1500)
  laptop.child = laptop.launch('--hidden')
  await until('its page', () => laptop.has('/').then((it) => it || laptop.has('/index.html')))
  await sleep(1500)
  assert.deepEqual(laptop.windows(), [''])
}

try {
  await main()
  step('All of it works.')
} catch (error) {
  console.error(error)
  for (const side of [desk, laptop]) {
    for (const it of await Browser.pages(side.port).catch(() => [])) {
      const path = new URL(it.url).pathname
      const page = await Browser.attach(side.port, path).catch(() => undefined)
      const text = await page?.run('document.body.innerText').catch(String)
      console.error(`${side.name} ${path}: ${String(text).replace(/\s+/g, ' ')}`, page?.problems)
      if (page) await side.shot(page, `failed-${path.replace(/\W/g, '')}`)
    }
  }
  process.exitCode = 1
} finally {
  for (const it of started) it.kill()
  await sleep(1500)
  try {
    rmSync(work, { recursive: true, force: true, maxRetries: 5, retryDelay: 500 })
  } catch (error) {
    console.error(`some files stay in ${work}: ${error}`)
  }
}
process.exit()
