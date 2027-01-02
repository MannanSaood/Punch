// The real desktop app and the `punch` command as two devices on one computer:
// files both ways, declined, stopped and continued, pairing, chat, TCP and UDP
// ports, terminals both ways, and what ends when a device is removed. No relay
// is allowed, so everything has to work directly. Windows only, like pair.ts,
// and only with a debug build of the app.
//
//   node --experimental-strip-types test/with-command.ts --app <punch-app.exe> --punch <punch.exe>
//     --server ws://127.0.0.1:8080 [--large <MB>] [--only files,devices,restart] [--shots <folder>]
//
// A step that fails does not stop those that do not need it. The end lists all.
import assert from 'node:assert/strict'
import { execFileSync, spawn, type ChildProcess } from 'node:child_process'
import { createHash, randomBytes } from 'node:crypto'
import { createSocket } from 'node:dgram'
import { closeSync, createReadStream, existsSync, mkdirSync, mkdtempSync, openSync, readdirSync, rmSync, writeFileSync, writeSync } from 'node:fs'
import { createServer } from 'node:http'
import type { AddressInfo } from 'node:net'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { parseArgs } from 'node:util'
import { Browser } from './browser.ts'
import { encoded, hears } from './drawn.ts'
import { helpers } from './in-page.ts'

const { values: args } = parseArgs({
  options: {
    app: { type: 'string' }, punch: { type: 'string' }, server: { type: 'string' },
    large: { type: 'string', default: '0' }, only: { type: 'string', default: 'files,devices,restart' }, shots: { type: 'string' },
  },
})
assert(process.platform === 'win32' && args.app && args.punch && args.server, 'see the start of this file')
const [program, punch, server] = [resolve(args.app), resolve(args.punch), args.server]
if (args.shots) mkdirSync(args.shots, { recursive: true })

const PORT = 9351
const CODE = /\b[0-9]{4}-[0-9A-Z]{3}-[0-9A-Z]{3}\b/
const work = mkdtempSync(join(tmpdir(), 'punch-both-'))
const [saved, arrived, out] = ['saved', 'arrived', 'out'].map((it) => join(work, it)) as [string, string, string]
for (const it of [saved, arrived, out, join(work, 'app')]) mkdirSync(it)
const started: ChildProcess[] = []
const began = Date.now()
const sleep = (time: number) => new Promise((done) => setTimeout(done, time))
const say = (text: string) => console.log(`${((Date.now() - began) / 1000).toFixed(0).padStart(4)} s  ${text}`)

async function until<T>(what: string, look: () => T | Promise<T>, time = 45_000): Promise<Exclude<NonNullable<T>, false>> {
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
    await sleep(60)
  }
}

// ─── Files ───

/** Random, but made and written in pieces, so that size costs no memory. */
function make(name: string, megabytes: number) {
  const file = openSync(join(out, name), 'w')
  for (let left = Math.round(megabytes * 16); left > 0; left--) writeSync(file, randomBytes(65536))
  closeSync(file)
  return join(out, name)
}

async function hash(path: string) {
  const sum = createHash('sha256')
  for await (const part of createReadStream(path)) sum.update(part)
  return sum.digest('hex')
}

async function same(name: string, folder: string) {
  assert(existsSync(join(folder, name)), `${name} is missing. There is: ${readdirSync(folder)}`)
  assert.equal(await hash(join(folder, name)), await hash(join(out, name)), name)
}

// ─── The command ───

class Command {
  child: ChildProcess
  said = ''
  /** How much of what it said was looked at. */
  read = 0
  ended: number | undefined
  args: string[]

  /** `file` is the command itself, or another program with the same devices. */
  constructor(args: string[], tool: string[] = [], file = punch) {
    this.args = args
    const all = file === punch ? [...tool, punch, '--server', server, ...args] : [file, server, ...args]
    this.child = spawn(all[0]!, all.slice(1), {
      cwd: arrived,
      env: { ...process.env, PUNCH_HOME: join(work, 'command'), PUNCH_KEY_STORE: 'file', PUNCH_RELAY: 'disabled' },
    })
    started.push(this.child)
    const hear = (data: Buffer) => (this.said += data)
    this.child.stdout!.on('data', hear)
    this.child.stderr!.on('data', hear)
    this.child.on('exit', (code) => (this.ended = code ?? -1))
  }

  /** Waits for something after what was waited for before. */
  async see(text: string | RegExp, time?: number) {
    const found = await until(`${text} from \`punch ${this.args.join(' ')}\``, () => {
      const rest = this.said.slice(this.read)
      const at = typeof text === 'string' ? rest.indexOf(text) : rest.search(text)
      return at < 0 ? undefined : { at, text: typeof text === 'string' ? text : rest.match(text)![0] }
    }, time).catch((error) => {
      throw new Error(`${error.message}. It said: ${this.said.slice(-1500)}`)
    })
    this.read += found.at + found.text.length
    return found.text
  }

  write = (text: string) => this.child.stdin!.write(`${text}\n`)

  /** Like a person, who first reads the question. */
  async answer(question: string | RegExp, text: string) {
    await this.see(question)
    await sleep(1200)
    this.write(text)
  }

  async approve() {
    await this.see('wants a TERMINAL')
    const number = (await this.see(/type \d{4} to give/)).match(/\d{4}/)![0]
    await sleep(1200)
    this.write(number)
  }

  async ends(good = true) {
    await until(`the end of \`punch ${this.args.join(' ')}\``, () => this.ended !== undefined)
    assert.equal(this.ended === 0, good, `it ended with ${this.ended}: ${this.said.slice(-1500)}`)
  }

  async kill() {
    this.child.kill()
    await until('the end', () => this.ended !== undefined || this.child.signalCode)
  }
}

const command = (...rest: string[]) => new Command(rest)
async function quick(...rest: string[]) {
  const it = command(...rest)
  await it.ends()
  return it.said
}

// ─── The app ───

let main: Browser
let app: ChildProcess

const attach = (path: string) =>
  until(`the page ${path}`, async () => (await Browser.attach(PORT, path)) ?? (path === '/' ? Browser.attach(PORT, '/index.html') : undefined))

async function open(...rest: string[]) {
  app = spawn(program, rest, {
    env: {
      ...process.env, PUNCH_HOME: join(work, 'app'), PUNCH_KEY_STORE: 'file', PUNCH_TEST_TWICE: '1',
      PUNCH_TEST_WEBVIEW: join(work, 'webview'), PUNCH_TEST_PORT: String(PORT),
    },
    stdio: 'inherit',
  })
  started.push(app)
  main = await attach('/')
  await until('an answer of Rust', () => invoke('overview'))
}

const invoke = (name: string, more: object = {}) =>
  main.run(`window.__TAURI_INTERNALS__.invoke(${JSON.stringify(name)}, ${JSON.stringify(more)}).catch((it) => { throw new Error(it.code + ': ' + it.message) })`)

async function session(id: string) {
  const it = (await invoke('overview')).sessions.find((one: any) => one.id === id)
  assert(it, `session ${id} is gone`)
  return it
}

/** Waits for a state, and fails at once if the session ends in another way. */
async function state(id: string, wanted: string, more: (it: any) => unknown = () => true, time?: number) {
  let last: any
  const found = until(`${wanted}`, async () => {
    last = await session(id)
    if (last.state.is === wanted && more(last)) return last
    if (['done', 'stopped', 'declined', 'failed'].includes(last.state.is)) return 'over'
  }, time)
  const it = await found.catch((error) => { throw new Error(`${error.message}, only ${JSON.stringify(last)}`) })
  assert.notEqual(it, 'over', `expected ${wanted}, but it is ${JSON.stringify(last)}`)
  return it
}

const questions = async () => (await Browser.pages(PORT)).some((it) => new URL(it.url).pathname === '/question.html')

/** Answers the question that is open, in its own window. */
async function asked(title: RegExp, button: string, all = false) {
  const page = await attach('/question.html').catch(async (error) => {
    const { sessions } = await invoke('overview')
    throw new Error(`${error.message}. The last sessions: ${JSON.stringify(sessions.slice(-2).map((it: any) => [it.kind, it.state]))}`)
  })
  await until('its title', () => page.run('!!document.querySelector("h1")'))
  const [shown, words] = await page.run('[document.querySelector("h1").textContent, [...document.querySelectorAll(".words li")].map((it) => it.textContent.trim())]')
  assert.match(shown, title)
  if (all) await page.run('document.querySelectorAll("input[type=checkbox]:not(:checked)").forEach((it) => it.click())')
  await page.run('dispatchEvent(new Event("focus"))')
  await until(button, () => page.run(`(() => { const it = [...document.querySelectorAll('button')].find((one) => one.textContent.trim() === ${JSON.stringify(button)}); if (!it || it.ariaDisabled === 'true') return false; it.click(); return true })()`))
  page.close()
  await until('the end of the question', async () => !(await questions()))
  return words as string[]
}

/** The number of a picked file. */
async function picked(name: string) {
  const it = (await invoke('overview')).picked.find((one: any) => one.file.name === name)
  assert(it, `${name} was not picked`)
  return it.id as string
}
const send = async (name: string, to: object = { with: 'code' }) => invoke('send', { files: [await picked(name)], to, copies: 1 }) as Promise<string>
const codeOf = async (id: string) => (await state(id, 'code')).state.code as string
const half = (it: any) => it.progress && it.progress.done > 0 && it.progress.done < it.progress.total * 0.8
const partial = (folder: string) => readdirSync(folder).some((it) => it.endsWith('.punch_partial'))

/** Text on the page of a terminal. */
const screen = (page: Browser) => page.run('document.querySelector(".xterm-rows")?.textContent ?? ""') as Promise<string>
async function terminal(listening: Command, device: string) {
  const from = Date.now()
  await invoke('open_terminal', { device })
  await listening.approve()
  const approved = Date.now()
  const page = await attach('/terminal.html')
  await until('the shell', async () => /[>$#]/.test(await screen(page)))
  say(`  approved after ${approved - from} ms, a shell ${Date.now() - approved} ms later`)
  return page
}
const over = (page: Browser, what: RegExp) =>
  until(`${what} in the terminal`, async () => what.test(await page.run('document.body.innerText')), 15_000)

// ─── What is tested ───

const results: { name: string; result: 'passed' | 'FAILED' | 'not tested'; why?: string }[] = []
async function test(name: string, run: () => Promise<string | void>, needs = true) {
  if (!needs) {
    results.push({ name, result: 'not tested', why: 'something it needs failed' })
    return false
  }
  say(name)
  try {
    const why = await run()
    results.push(why ? { name, result: 'not tested', why } : { name, result: 'passed' })
    return !why
  } catch (error) {
    results.push({ name, result: 'FAILED', why: String(error) })
    console.error(error)
    if (args.shots) await main?.picture().then((it) => writeFileSync(join(args.shots!, `both-${results.length}.png`), it)).catch(() => {})
    // A question that stayed open would be in the way of the next one.
    await invoke('stop_all').catch(() => {})
    return false
  }
}

/** The server lets one address connect about 20 times a minute, and here both
 * devices have the same one. */
async function pause() {
  say('  a pause, so that the server does not refuse this address')
  await sleep(40_000)
}

const speed = (bytes: number, from: number) => `${(bytes / 1e6 / ((Date.now() - from) / 1000)).toFixed(0)} MB/s`

async function files() {
  await test('app sends, command accepts', async () => {
    const id = await send('one.bin')
    const receiver = command('receive', await codeOf(id), '--dest', arrived)
    await receiver.answer('Accept?', 'yes')
    await receiver.ends()
    assert.equal((await state(id, 'done')).connection, 'direct')
    await same('one.bin', arrived)
  })

  await test('app sends, command declines', async () => {
    const id = await send('two.bin')
    const receiver = command('receive', await codeOf(id), '--dest', arrived)
    await receiver.answer('Accept?', 'no')
    await receiver.see('rejected')
    await state(id, 'declined')
    assert(!existsSync(join(arrived, 'two.bin')))
  })

  await test('command sends, app accepts', async () => {
    const sender = command('send', make('three.bin', 3))
    const id = await invoke('open_code', { code: await sender.see(CODE) })
    await asked(/sends you a file/, 'Accept')
    assert.equal((await state(id, 'done')).connection, 'direct')
    await sender.see('arrived intact')
    await sender.ends()
    await same('three.bin', saved)
  })

  await test('command sends, app declines', async () => {
    const sender = command('send', make('four.bin', 1))
    const id = await invoke('open_code', { code: await sender.see(CODE) })
    await asked(/sends you a file/, 'Decline')
    await state(id, 'declined')
    await sender.ends(false)
    assert(!existsSync(join(saved, 'four.bin')))
  })

  await test('app sends, command is killed and continues with the same code', async () => {
    const id = await send('continue-out.bin')
    const code = await codeOf(id)
    const first = command('receive', code, '--dest', arrived)
    await first.answer('Accept?', 'yes')
    await state(id, 'running', half)
    await first.kill()
    assert(partial(arrived), 'nothing to continue with')
    const killed = Date.now()
    const lost = await state(id, 'lost', undefined, 90_000)
    say(`  the app noticed after ${((Date.now() - killed) / 1000).toFixed(0)} s`)
    assert.equal(lost.state.code, code)
    const second = command('receive', code, '--dest', arrived)
    await second.answer('Accept?', 'yes')
    await second.ends()
    await state(id, 'done')
    await same('continue-out.bin', arrived)
    assert(!partial(arrived), 'something is left')
  })

  await test('command sends, app stops and continues with the same code', async () => {
    const sender = command('send', make('continue-in.bin', 120))
    const code = await sender.see(CODE)
    const first = await invoke('open_code', { code })
    await asked(/sends you a file/, 'Accept')
    await state(first, 'running', half)
    await invoke('stop', { id: first })
    await state(first, 'stopped')
    assert(partial(saved), 'nothing to continue with')
    assert(!existsSync(join(saved, 'continue-in.bin')))
    const second = await until('the code to be free again', () => invoke('open_code', { code }).then(async (id: string) => {
      const it = await until('an answer', async () => {
        const now = await session(id)
        return ['question', 'failed'].includes(now.state.is) && now
      })
      return it.state.is === 'question' && id
    }), 90_000)
    await asked(/sends you a file/, 'Accept')
    await state(second, 'done')
    await sender.ends()
    await same('continue-in.bin', saved)
    assert(!partial(saved), 'something is left')
  })

  await test('app stops while it sends, and the command says so', async () => {
    const id = await send('stop.bin')
    const receiver = command('receive', await codeOf(id), '--dest', arrived)
    await receiver.answer('Accept?', 'yes')
    await state(id, 'running', half)
    await invoke('stop', { id })
    await state(id, 'stopped')
    await receiver.ends(false)
    assert(!existsSync(join(arrived, 'stop.bin')), 'an incomplete file looks complete')
  })

  const large = Number(args.large)
  if (large) {
    await test(`large file of ${large} MB from the app`, async () => {
      const id = await send('large-out.bin')
      const receiver = command('receive', await codeOf(id), '--dest', arrived)
      await receiver.answer('Accept?', 'yes')
      const from = Date.now()
      await state(id, 'done', undefined, 1_800_000)
      say(`  ${speed(large * 2 ** 20, from)}, debug build of the app`)
      await receiver.ends()
      await same('large-out.bin', arrived)
      rmSync(join(arrived, 'large-out.bin'))
    })
    await test(`large file of ${large} MB from the command`, async () => {
      const sender = command('send', join(out, 'large-out.bin'))
      const id = await invoke('open_code', { code: await sender.see(CODE, 600_000) })
      await asked(/sends you a file/, 'Accept')
      const from = Date.now()
      await state(id, 'done', undefined, 1_800_000)
      say(`  ${speed(large * 2 ** 20, from)}, debug build of the app`)
      await sender.ends()
      await same('large-out.bin', saved)
      rmSync(join(saved, 'large-out.bin'))
    })
  }
}

async function devices() {
  /** Windows keeps whole runs of ports for itself, and more of them on some
   * computers. So ask for one that works for TCP and UDP. */
  const free = async (): Promise<number> => {
    for (;;) {
      const tcp = createServer()
      await new Promise<void>((done) => tcp.listen(0, '127.0.0.1', done))
      const it = (tcp.address() as AddressInfo).port
      const udp = createSocket('udp4')
      const works = await new Promise<boolean>((done) => {
        udp.once('error', () => done(false))
        udp.bind(it, '127.0.0.1', () => done(true))
      })
      if (works) udp.close()
      await new Promise((done) => tcp.close(done))
      if (works) return it
    }
  }
  const web = createServer((_, response) => void response.end('over tcp'))
  const port = await free()
  await new Promise<void>((done) => web.listen(port, '127.0.0.1', done))
  const echo = createSocket('udp4')
  echo.on('message', (data, from) => echo.send(`over udp: ${data}`, from.port, from.address))
  await new Promise<void>((done) => echo.bind(port, '127.0.0.1', done))
  /** Whether a local port reaches both services. */
  const reaches = async (local: number) => {
    const page = await fetch(`http://127.0.0.1:${local}`, { signal: AbortSignal.timeout(4000), headers: { connection: 'close' } })
    assert.equal(await page.text(), 'over tcp')
    const socket = createSocket('udp4')
    try {
      const answer = new Promise<string>((done) => socket.on('message', (it) => done(String(it))))
      await until('an answer over UDP', () => {
        socket.send('hello', local, '127.0.0.1')
        return Promise.race([answer, sleep(400)])
      }, 8000)
      assert.equal(await answer, 'over udp: hello')
    } finally {
      socket.close()
    }
    return true
  }
  /** Or say what the command and the app made of it. */
  const opens = (local: number, using: Command, id: string, look = () => reaches(local)) =>
    until('the port', look).catch(async (error) => {
      throw new Error(`${error.message}. The command ended with ${using.ended} and said: ${using.said}. The app: ${JSON.stringify(await session(id))}`)
    })
  const closed = (local: number) => until('the end of the port', () =>
    fetch(`http://127.0.0.1:${local}`, { signal: AbortSignal.timeout(1000) }).then(() => false, () => true))

  let box = ''
  let listening: Command | undefined
  const listen = async () => {
    listening = command('listen', '--share', `${port}=Desk`, '--udp', '--dest', arrived)
    await listening.see('Ready.')
    await until('the app to reach it', async () => (await invoke('online')).includes(box))
  }

  const paired = await test('app shows a code, command pairs, same words on both', async () => {
    await invoke('set_name', { name: 'Desk' })
    await quick('devices', 'name', 'Box')
    const id = await invoke('pair')
    const guest = command('pair', await codeOf(id))
    await guest.see('calls itself "Desk"')
    const theirs = (await guest.see(/\n {4}\S+( {2}\S+){3,}/)).trim().split(/ +/)
    await sleep(300)
    const [ours] = await Promise.all([asked(/^Does Box show the same words/, 'They match'), guest.answer('same on both devices?', 'yes')])
    assert.deepEqual(ours, theirs)
    await asked(/^What may Box do/, 'Save', true)
    await guest.see('Paired with "Desk"')
    await guest.ends()
    await state(id, 'done')
    const known = await invoke('devices')
    assert.equal(known.length, 1)
    box = known[0].id
  })

  await test('nothing is allowed by pairing alone', async () => {
    const it = command('listen', '--dest', arrived)
    await it.see('Ready.')
    await until('the device', async () => (await invoke('online')).includes(box))
    const view = await invoke('look', { device: box })
    assert.deepEqual(view, { permissions: [], ports: [], battery: null })
    const id = await send('denied.bin', { with: 'device', id: box })
    const end = await until('the end', async () => { const now = await session(id); return now.state.is === 'failed' && now })
    assert.match(end.state.error.code, /needs_permission|not_allowed/)
    await it.kill()
  }, paired)

  const allowed = await test('command gives permissions, and the app sees them', async () => {
    const allowing = command('devices', 'allow', 'Desk', 'files', 'ports', 'chat', 'terminal')
    await allowing.answer('(yes/no)', 'yes')
    await allowing.ends()
    const switching = command('devices', 'terminals', 'on')
    await switching.answer('(yes/no)', 'yes')
    await switching.ends()
    await listen()
    const view = await until('the permissions', async () => { const it = await invoke('look', { device: box }); return it.permissions.length === 4 && it })
    assert.equal(view.ports[0].port, port)
  }, paired)

  await test('app sends to the paired command', async () => {
    const id = await send('to-device.bin', { with: 'device', id: box })
    await listening!.see('Desk wants to send')
    await listening!.answer('Accept?', 'yes')
    assert.equal((await state(id, 'done')).connection, 'direct')
    await same('to-device.bin', arrived)
  }, allowed)

  await test('command sends to the paired app', async () => {
    const sender = command('send', make('from-device.bin', 2), '--to', 'Desk')
    await asked(/^Box sends you a file/, 'Accept')
    await sender.see('Sent.')
    await sender.ends()
    await same('from-device.bin', saved)
  }, allowed)

  await test('chat that the app starts', async () => {
    const id = await invoke('chat', { with: { with: 'device', id: box } })
    await listening!.see('Desk wants to chat')
    await listening!.answer('Accept?', 'yes')
    await state(id, 'running')
    await invoke('say', { id, text: 'hello from the app \u001b[31m<b>' })
    const line = await listening!.see(/hello from the app .*/)
    assert(!line.includes('\u001b[31m'), 'control characters of the message reached the terminal')
    listening!.write('hello from the command')
    await until('the answer', async () => (await invoke('messages', { id })).some((it: any) => !it.mine && it.text === 'hello from the command'))
    listening!.write('/leave')
    await listening!.see('is over')
    await until('the end', async () => ['done', 'stopped'].includes((await session(id)).state.is))
  }, allowed)

  await test('chat that the command starts', async () => {
    const chatting = command('chat', 'Desk')
    await asked(/^Box wants to chat/, 'Accept')
    const it = await until('the chat', async () => (await invoke('overview')).sessions.find((one: any) => one.kind === 'chat' && one.state.is === 'running'))
    chatting.write('first message')
    await until('the message', async () => (await invoke('messages', { id: it.id })).some((one: any) => one.text === 'first message'))
    await invoke('say', { id: it.id, text: 'and back' })
    await chatting.see('and back')
    await invoke('stop', { id: it.id })
    await until('the end of the command', () => chatting.ended !== undefined)
  }, allowed)

  await pause()
  await test('app uses a port of the command, TCP and UDP', async () => {
    const shared = (await invoke('look', { device: box })).ports[0]
    const id = await invoke('use_port', { device: box, port: shared, localPort: null })
    const it = await state(id, 'running', (one) => one.port?.local_port)
    await reaches(it.port.local_port)
    await invoke('stop', { id })
    await closed(it.port.local_port)
  }, allowed)

  await test('command uses a port of the app, TCP and UDP', async () => {
    const id = await invoke('share_port', { share: { port, protocol: 'both', name: 'test', to: { with: 'device', id: box } } })
    const local = await free()
    const using = command('forward', 'use', 'Desk', String(port), '--local', String(local))
    await opens(local, using, id)
    await invoke('stop', { id })
    await closed(local)
    await using.kill()
  }, allowed)

  await test('port with a code, from the app to the command', async () => {
    const id = await invoke('share_port', { share: { port, protocol: 'both', to: { with: 'code' }, uses: 1 } })
    const local = await free()
    const using = command('forward', 'connect', await codeOf(id), '--local', String(local))
    await using.answer('Connect?', 'yes')
    await opens(local, using, id)
    await invoke('stop', { id })
    await closed(local)
    await using.kill()
  })

  await test('port with a code, from the command to the app', async () => {
    const sharing = command('forward', 'expose', String(port), '--udp')
    const id = await invoke('open_code', { code: await sharing.see(CODE) })
    await asked(/offers you a port/, 'Accept')
    const it = await state(id, 'running', (one) => one.port?.local_port)
    await reaches(it.port.local_port)
    await sharing.kill()
    await until('the end', async () => !['running', 'trying'].includes((await session(id)).state.is), 60_000)
  })

  const works = await test('app has a terminal on the command, stopped with `punch stop`', async () => {
    const page = await terminal(listening!, box)
    await page.run('document.querySelector(".xterm-helper-textarea").focus()')
    await page.type('cd / ; echo punch$(1+1)works')
    await page.key('Enter')
    await until('the output', async () => (await screen(page)).includes('punch2works'), 20_000)
    await quick('stop')
    await over(page, /stopped/i)
    page.close()
    await listening!.see('The terminal is closed')
  }, allowed)

  await test('taking the permission away ends a terminal of the app', async () => {
    await until('no page of a terminal', async () => {
      const page = await Browser.attach(PORT, '/terminal.html')
      if (!page) return true
      await page.run('void window.__TAURI_INTERNALS__.invoke("terminal_close")').catch(() => {})
      page.close()
    })
    const page = await terminal(listening!, box)
    const from = Date.now()
    await quick('devices', 'deny', 'Desk', 'terminal')
    await over(page, /no longer|stopped|removed|not allow|ended/i)
    say(`  over after ${Date.now() - from} ms, with the start of the command`)
    page.close()
  }, works)

  await pause()
  let shell: Command | undefined
  const hosts = await test('command has a terminal on the app, after a person allows it', async () => {
    if (!(await invoke('this_device')).can_host) return 'this account has special rights, and Punch refuses then'
    const winpty = ['C:/Program Files/Git/usr/bin/winpty.exe'].find(existsSync)
    if (!winpty) return 'needs winpty of Git for Windows'
    const turning = invoke('ask_hosting')
    await asked(/^Let paired devices ask/, 'Turn on')
    assert.equal(await turning, true)
    shell = new Command(['shell', 'Desk'], [winpty, '-Xallow-non-tty', '-Xplain'])
    await asked(/^Box wants to control this computer/, 'Allow this once')
    await shell.see('To leave')
    await sleep(1500)
    shell.child.stdin!.write('cd / ; echo punch$(1+1)works\r')
    await shell.see('punch2works')
    const hosted = (await invoke('overview')).sessions.find((it: any) => it.kind === 'hosted_terminal')
    assert.equal(hosted.state.is, 'running')
    assert((await invoke('watched')).includes('punch2works'), 'the person here sees what happens')
  }, allowed)

  await test('removing the device in the app ends its terminal and its port at once', async () => {
    const id = await invoke('share_port', { share: { port, protocol: 'tcp', to: { with: 'device', id: box } } })
    const local = await free()
    const using = command('forward', 'use', 'Desk', String(port), '--local', String(local))
    await opens(local, using, id, () => fetch(`http://127.0.0.1:${local}`, { headers: { connection: 'close' } }).then((it) => it.ok))
    const removing = invoke('ask_remove', { device: box })
    await asked(/^Remove Box/, 'Remove device')
    assert.equal(await removing, true)
    const from = Date.now()
    if (hosts) await shell!.see('Back on this computer', 10_000)
    await closed(local)
    say(`  over after ${Date.now() - from} ms`)
    assert.equal((await invoke('devices')).length, 0)
    assert(!['running'].includes((await session(id).catch(() => ({ state: { is: 'gone' } }))).state.is))
    const again = command('send', make('removed.bin', 1), '--to', 'Desk')
    await again.ends(false)
    assert(!(await questions()), 'a removed device can still ask')
    await using.kill()
  }, allowed)

  await listening?.kill()
  web.close()
  echo.close()
}

async function restart() {
  await test('after a new start, a paired command still reaches the app', async () => {
    await invoke('set_name', { name: 'Desk' })
    await quick('devices', 'name', 'Box')
    const id = await invoke('pair')
    const guest = command('pair', await codeOf(id))
    await guest.see('calls itself "Desk"')
    await Promise.all([asked(/^Does Box show/, 'They match'), guest.answer('same on both devices?', 'yes')])
    await asked(/^What may Box do/, 'Save', true)
    await guest.ends()
    const before = await invoke('this_device')
    main.close()
    app.kill()
    await sleep(2500)
    await open()
    assert.deepEqual(await invoke('this_device'), before)
    const sender = await until('the app to be reachable', async () => {
      const it = command('send', join(out, 'one.bin'), '--to', 'Desk')
      await until('a question or a no', async () => it.ended !== undefined || (await questions()))
      return it.ended === undefined && it
    }, 60_000)
    await asked(/^Box sends you a file/, 'Accept')
    await sender.ends()
    await same('one.bin', saved)
  })

  await test('the screen of a phone is seen and used in a window', async () => {
    // Nobody films a phone here, so these are drawn.
    const film = await main.run(`(${encoded})(20).then((all) => all.map((it) => btoa(String.fromCharCode(...it))))`)
    writeFileSync(join(work, 'film'), Buffer.concat(film.flatMap((it: string) => {
      const data = Buffer.from(it, 'base64')
      const length = Buffer.alloc(4)
      length.writeUInt32BE(data.length)
      return [length, data]
    })))
    await quick('devices', 'allow', 'Desk', 'phone')
    const phone = new Command(['be', join(work, 'film')], [], join(punch, '..', 'examples', 'phone.exe'))
    await phone.see('ready')
    const device = (await invoke('devices'))[0].id
    await until('the phone', async () => (await invoke('online')).includes(device))
    await invoke('open_phone', { device })
    const window = await attach('/phone.html')
    await phone.see('shown to Desk')
    const color = (y: number) => window.run(`[...document.querySelector('canvas').getContext('2d').getImageData(180, ${y}, 1, 1).data].map((it) => it > 120).join()`)
    await until('the picture', async () => (await color(200)) === 'true,false,false,true' && (await color(600)) === 'false,false,true,true')
    // The example plays the same pieces again and again.
    await window.run(hears)
    await until('the sound', () => window.run('heard.filter((it) => it > 0.005 && it < 0.02).length > 20'))
    if (args.shots) writeFileSync(join(args.shots, 'both-phone.png'), await window.picture())
    const first = await window.run('document.querySelector("canvas").getBoundingClientRect().toJSON()')
    const mouse = (type: string, y: number) =>
      window.call('Input.dispatchMouseEvent', { type, x: first.x + first.width / 2, y: first.y + first.height * y, button: 'left', buttons: type === 'mouseReleased' ? 0 : 1, clickCount: 1 })
    await mouse('mousePressed', 0.75)
    await mouse('mouseReleased', 0.75)
    await phone.see(/hears {"do":"touch","phase":"down","x":3\d{4},"y":49\d{3}}/)
    await phone.see('"up"')
    await window.type('hi')
    await phone.see('hears {"do":"type","text":"hi"}')
    await window.run(`(${helpers})(); press('Home')`)
    await phone.see('hears {"do":"key","key":"home"}')
    const now = (await invoke('overview')).sessions.find((it: any) => it.kind === 'phone')
    assert.deepEqual([now.state.is, now.connection, now.touches, now.paused], ['running', 'direct', true, false])
    // Nothing else is open to this window, and nobody else may use the phone.
    for (const [page, name, more] of [[window, 'overview', {}], [window, 'open_phone', { device }], [main, 'phone_act', { input: { do: 'key', key: 'home' } }]] as const)
      assert.match(await page.run(`window.__TAURI_INTERNALS__.invoke('${name}', ${JSON.stringify(more)}).then(() => 'it worked', (it) => it.message ?? String(it))`), /not allowed|may not|not found/i, name)
    // A person closes the window.
    execFileSync('powershell', ['-NoProfile', '-ExecutionPolicy', 'Bypass', '-File', fileURLToPath(new URL('windows.ps1', import.meta.url)), '-do', 'close-phone', '-id', String(app.pid)])
    await phone.see('not shown any more')
    await state(now.id, 'stopped').catch(() => state(now.id, 'done'))
    await phone.kill()
  })
}

try {
  const large = Number(args.large)
  const all = [make('one.bin', 2), make('two.bin', 1), make('continue-out.bin', 120), make('stop.bin', 120), make('to-device.bin', 2), make('denied.bin', 1)]
  if (large) all.push(make('large-out.bin', large))
  writeFileSync(join(work, 'app', 'app.json'), JSON.stringify({ server, folder: saved, relay: 'disabled' }))
  say('the app starts')
  await open('--send', ...all)
  await until('the picked files', async () => (await invoke('overview')).picked.length === all.length)
  for (const [name, part] of Object.entries({ files, devices, restart })) if (args.only.split(',').includes(name)) await part()
  assert.deepEqual(main!.problems, [], 'the page had errors')
} catch (error) {
  console.error(error)
  results.push({ name: 'the test itself', result: 'FAILED', why: String(error) })
} finally {
  // By their numbers: only what this test started, and what that started.
  for (const it of started)
    if (it.exitCode === null && it.signalCode === null)
      try {
        execFileSync('taskkill', ['/T', '/F', '/PID', String(it.pid)], { stdio: 'ignore' })
      } catch {}
  await sleep(1500)
  try {
    rmSync(work, { recursive: true, force: true, maxRetries: 5, retryDelay: 500 })
  } catch (error) {
    console.error(`some files stay in ${work}: ${error}`)
  }
}
console.log()
for (const it of results) console.log(`${it.result.padEnd(10)}  ${it.name}${it.why ? `  (${it.why.slice(0, 500)})` : ''}`)
const failed = results.filter((it) => it.result === 'FAILED').length
say(failed ? `${failed} of ${results.length} failed.` : 'All of it works.')
process.exit(failed ? 1 : 0)
