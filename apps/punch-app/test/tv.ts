// Shows a drawn picture on a pretended TV with the real app. Windows only.
//
//   node test/tv.ts --app <punch-app.exe> --tv <the test program of punch-tv> --file <for the pictures>
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { mkdtempSync, statSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { parseArgs } from 'node:util'

const { values: args } = parseArgs({
  options: {
    app: { type: 'string' }, tv: { type: 'string' }, file: { type: 'string' },
    seconds: { type: 'string', default: '10' }, loses: { type: 'string', default: '0' },
  },
})
assert(args.app && args.tv && args.file, 'see the start of this file')
const PORT = 9344
const ADDRESS = '127.0.0.1:18009'
const work = mkdtempSync(join(tmpdir(), 'punch-tv-'))
const sleep = (time: number) => new Promise((done) => setTimeout(done, time))

const common = { ...process.env, PUNCH_TEST_TV: ADDRESS }
const fake = spawn(resolve(args.tv), ['a_tv_to_try', '--ignored', '--nocapture'], {
  env: { ...common, PUNCH_TEST_FILE: resolve(args.file), PUNCH_TEST_LOSES: args.loses },
})
let said = ''
fake.stdout.on('data', (it) => (said += it))
fake.stderr.on('data', (it) => (said += it))
const app = spawn(resolve(args.app), [], {
  env: {
    ...common, PUNCH_HOME: join(work, 'app'), PUNCH_KEY_STORE: 'file', PUNCH_TEST_TWICE: '1',
    PUNCH_TEST_WEBVIEW: join(work, 'webview'), PUNCH_TEST_PORT: String(PORT),
  },
  stdio: 'inherit',
})

async function until<T>(what: string, look: () => Promise<T>, time = 30_000): Promise<T> {
  for (const end = Date.now() + time; ; await sleep(200)) {
    const it = await look().catch(() => undefined)
    if (it) return it
    if (Date.now() > end) throw new Error(`waited in vain for ${what}`)
  }
}

/** Runs something in a page, as if somebody had clicked. */
async function page(path: string) {
  type Target = { type: string; url: string; webSocketDebuggerUrl: string }
  const target = await until(path, async () => {
    const all: Target[] = await (await fetch(`http://127.0.0.1:${PORT}/json`)).json()
    return all.find((it) => it.type === 'page' && new URL(it.url).pathname === path)
  })
  const socket = new WebSocket(target!.webSocketDebuggerUrl)
  await new Promise((done) => (socket.onopen = done))
  let next = 0
  const open = new Map<number, (it: any) => void>()
  socket.onmessage = ({ data }) => {
    const it = JSON.parse(String(data))
    if (it.method === 'Runtime.consoleAPICalled') console.log('  page:', ...it.params.args.map((it: any) => it.value ?? it.description))
    open.get(it.id)?.(it)
  }
  socket.send(JSON.stringify({ id: ++next, method: 'Runtime.enable' }))
  return async (expression: string) => {
    const id = ++next
    const params = { expression, awaitPromise: true, returnByValue: true, userGesture: true }
    const answer = new Promise<any>((done) => open.set(id, done))
    socket.send(JSON.stringify({ id, method: 'Runtime.evaluate', params }))
    const { result, exceptionDetails } = (await answer).result
    if (exceptionDetails) throw new Error(exceptionDetails.exception?.description ?? 'it failed')
    return result.value
  }
}
const press = (text: string) => `[...document.querySelectorAll('button')].find((it) => it.innerText.includes(${JSON.stringify(text)})).click()`

let ok = false
try {
  const main = await page('/')
  await until('the page', () => main(`!!document.querySelector('[aria-label="Devices"], nav button')`))
  await main(`window.__TAURI_INTERNALS__.invoke('open_tv')`)
  const tv = await page('/tv.html')
  // Nothing of the screen of whoever runs this: a drawn picture and a tone. The
  // number of each picture is in its left half, as 8 black or white fields.
  await tv(`navigator.mediaDevices.getDisplayMedia = async () => {
    const canvas = Object.assign(document.createElement('canvas'), { width: 1280, height: 720 })
    const draw = canvas.getContext('2d', { willReadFrequently: true })
    let number = 0
    setInterval(() => {
      number += 1
      draw.fillStyle = 'hsl(' + number * 3 + ' 60% 50%)'
      draw.fillRect(640, 0, 640, 720)
      for (let bit = 0; bit < 8; bit += 1) {
        draw.fillStyle = (number >> bit) & 1 ? '#fff' : '#000'
        draw.fillRect(0, bit * 90, 640, 90)
      }
    }, 33)
    const sound = new AudioContext({ sampleRate: 48000 })
    const [tone, to] = [sound.createOscillator(), sound.createMediaStreamDestination()]
    tone.connect(to)
    tone.start()
    return new MediaStream([...canvas.captureStream(30).getTracks(), ...to.stream.getTracks()])
  }`)
  await until('the TV', () => tv(`document.body.innerText.includes('Test TV')`))
  await tv(press('Test TV'))
  await until('the question', () => tv(`document.body.innerText.includes('Is this really your TV?')`))
  await tv(press('Show anyway'))
  await until('the pictures', () => tv(`document.body.innerText.includes('Shows your screen')`))
  await sleep(Number(args.seconds) * 1000)
  assert(await tv(`document.body.innerText.includes('Shows your screen')`), 'it is not shown any more')
  await tv(press('Stop'))
  await until('the end', () => tv(`document.body.innerText.includes('Show on a TV')`))
  await until('the TV to hear it', async () => said.includes('test result'))
  console.log(said)
  assert(said.includes('STOP') && statSync(args.file).size > 10_000)
  ok = true
} finally {
  if (!ok) console.log(said)
  app.kill()
  fake.kill()
}
console.log('ok')
process.exit(0)
