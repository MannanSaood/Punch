// The smallest client of a Chromium without a window that these tests need.
import assert from 'node:assert/strict'
import { spawn, type ChildProcess } from 'node:child_process'
import { existsSync, mkdtempSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'

const PLACES = [
  process.env.CHROME, 'C:/Program Files/Google/Chrome/Application/chrome.exe', '/usr/bin/google-chrome',
  '/usr/bin/chromium', '/Applications/Google Chrome.app/Contents/MacOS/Google Chrome',
]

export class Browser {
  #child: ChildProcess | undefined
  #folder: string
  #socket!: WebSocket
  #next = 1
  #open = new Map<number, (answer: any) => void>()
  /** Errors of the page, and whatever its security policy stopped. */
  problems: string[] = []
  requests: string[] = []
  #script = ''

  private constructor(child?: ChildProcess, folder = '') {
    this.#child = child
    this.#folder = folder
  }

  /** The pages of a program that lets this in. */
  static async pages(port: number): Promise<{ type: string; url: string; webSocketDebuggerUrl: string }[]> {
    const all: any[] = await (await fetch(`http://127.0.0.1:${port}/json`)).json()
    return all.filter((it) => it.type === 'page')
  }

  static async attach(port: number, path: string): Promise<Browser | undefined> {
    const found = (await Browser.pages(port)).find((it) => new URL(it.url).pathname === path)
    if (!found) return undefined
    const it = new Browser()
    await it.#connect(found.webSocketDebuggerUrl)
    return it
  }

  async #connect(address: string) {
    this.#socket = new WebSocket(address)
    await new Promise((done, failed) => {
      this.#socket.onopen = done
      this.#socket.onerror = failed
    })
    this.#socket.onmessage = ({ data }) => this.#heard(JSON.parse(String(data)))
    for (const domain of ['Page', 'Runtime', 'Log', 'Network']) await this.call(`${domain}.enable`)
  }

  static async start(): Promise<Browser> {
    const chrome = PLACES.find((it) => it && existsSync(it))
    assert(chrome, 'no Chrome found: set CHROME')
    const folder = mkdtempSync(join(tmpdir(), 'punch-screens-'))
    const child = spawn(chrome, [
      '--headless=new', '--remote-debugging-port=0', `--user-data-dir=${folder}`, '--no-first-run', '--disable-gpu',
      '--disable-extensions', '--disable-background-networking', '--mute-audio', 'about:blank',
      // Containers of continuous integration have no sandbox for it.
      ...(process.env.CI ? ['--no-sandbox'] : []),
    ])
    const it = new Browser(child, folder)
    const port = await new Promise<string>((done, failed) => {
      let said = ''
      child.stderr!.on('data', (data) => {
        said += data
        const found = /ws:\/\/127\.0\.0\.1:(\d+)/.exec(said)
        if (found) done(found[1]!)
      })
      child.on('exit', () => failed(new Error(`Chrome ended: ${said}`)))
    })
    await it.#connect((await Browser.pages(Number(port)))[0]!.webSocketDebuggerUrl)
    // As if this window were in front, or nothing gets the focus.
    await it.call('Emulation.setFocusEmulationEnabled', { enabled: true })
    return it
  }

  #heard(it: any) {
    if (it.id) {
      this.#open.get(it.id)?.(it)
      this.#open.delete(it.id)
    } else if (it.method === 'Runtime.exceptionThrown')
      this.problems.push(it.params.exceptionDetails.exception?.description ?? it.params.exceptionDetails.text)
    else if (it.method === 'Runtime.consoleAPICalled' && it.params.type === 'error')
      this.problems.push(it.params.args.map((arg: any) => arg.value ?? arg.description).join(' '))
    else if (it.method === 'Log.entryAdded' && it.params.entry.level === 'error') this.problems.push(it.params.entry.text)
    else if (it.method === 'Network.requestWillBeSent') this.requests.push(it.params.request.url)
  }

  call(method: string, params: object = {}): Promise<any> {
    const id = this.#next++
    return new Promise((done, failed) => {
      const timer = setTimeout(() => failed(new Error(`no answer to ${method}`)), 20_000)
      this.#open.set(id, (answer) => {
        clearTimeout(timer)
        if (answer.error) failed(new Error(`${method}: ${answer.error.message}`))
        else done(answer.result)
      })
      this.#socket.send(JSON.stringify({ id, method, params }))
    })
  }

  /** As if the person asked the system for less movement, or not. */
  async still(on: boolean) {
    await this.call('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-reduced-motion', value: on ? 'reduce' : 'no-preference' }] })
  }

  /** Opens a page, with a script that runs before all others. */
  async open(address: string, script: string) {
    if (this.#script) await this.call('Page.removeScriptToEvaluateOnNewDocument', { identifier: this.#script })
    this.#script = (await this.call('Page.addScriptToEvaluateOnNewDocument', { source: script })).identifier
    this.problems = []
    await this.call('Page.navigate', { url: address })
  }

  async run(expression: string): Promise<any> {
    const { result, exceptionDetails } = await this.call('Runtime.evaluate', {
      expression, awaitPromise: true, returnByValue: true,
    })
    if (exceptionDetails) throw new Error(exceptionDetails.exception?.description ?? exceptionDetails.text)
    return result.value
  }

  async until(expression: string, time = 5000) {
    const end = Date.now() + time
    for (;;) {
      if (await this.run(expression).catch(() => false)) return
      if (Date.now() > end) throw new Error(`waited in vain for ${expression}`)
      await new Promise((done) => setTimeout(done, 25))
    }
  }

  size(width: number, height: number) {
    return this.call('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: false })
  }

  /** A key like from a keyboard: `Tab`, `Enter`, `Ctrl+o`, `Shift+F6`. */
  async key(name: string) {
    const parts = name.split(/\+(?=.)/)
    const key = parts.pop()!
    const modifiers = parts.reduce((sum, it) => sum + { Alt: 1, Ctrl: 2, Meta: 4, Shift: 8 }[it]!, 0)
    const text = { Enter: '\r', ' ': ' ' }[key] ?? (key.length === 1 && !modifiers ? key : undefined)
    const code = { Tab: 9, Enter: 13, Escape: 27, ' ': 32, ArrowUp: 38, ArrowDown: 40, F6: 117 }[key] ?? key.toUpperCase().charCodeAt(0)
    const event = { key, modifiers, windowsVirtualKeyCode: code }
    await this.call('Input.dispatchKeyEvent', { type: text ? 'keyDown' : 'rawKeyDown', text, ...event })
    await this.call('Input.dispatchKeyEvent', { type: 'keyUp', ...event })
  }

  type = (text: string) => this.call('Input.insertText', { text })

  async picture(): Promise<Buffer> {
    return Buffer.from((await this.call('Page.captureScreenshot', { format: 'png' })).data, 'base64')
  }

  close() {
    this.#socket.close()
  }

  async end() {
    if (!this.#child) return this.close()
    const gone = new Promise((done) => this.#child!.once('exit', done))
    this.#socket.close()
    this.#child.kill()
    await gone
    // Windows frees the files a moment later. This is a temporary folder anyway.
    try {
      rmSync(this.#folder, { recursive: true, force: true, maxRetries: 5, retryDelay: 200 })
    } catch {}
  }
}
