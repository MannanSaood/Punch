// What only a phone does: the screens, tapped like a person does, and what goes
// on when nobody looks. `drive.ts` calls this with an emulator.
import assert from 'node:assert/strict'
import { execFileSync, spawnSync } from 'node:child_process'
import { createHash, randomBytes } from 'node:crypto'
import { mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { createServer } from 'node:http'
import type { AddressInfo } from 'node:net'
import { basename, join } from 'node:path'

type Page = { run(it: string): Promise<any>; invoke(command: string, args?: object): Promise<any>; close(): void; early(source: string): void }
type Command = { child: { stdin: { write(it: string): void } | null; kill(): void }; said: string; ended: number | null | undefined }
type Tools = {
  PACKAGE: string
  work: string
  adb: (...rest: string[]) => string
  until: <T>(what: string, look: () => T | Promise<T>, time?: number) => Promise<Exclude<NonNullable<T>, false>>
  step: (text: string) => void
  shot: (name: string) => void
  /** A picture that was made here. */
  keep: (name: string, png: Buffer) => void
  tap: (text: string) => Promise<void>
  answer: (yes: string) => Promise<void>
  command: (home: string, ...rest: string[]) => Command
  clipboard: (home: string, ...rest: string[]) => Command
  seeing: (home: string, ...rest: string[]) => Command
  pretendedTv: (...rest: string[]) => Command
  /** Puts the full version over the one that is there. */
  becomeFull: () => void
  open: (byIcon?: boolean) => Promise<void>
  attach: () => Promise<Page>
  /** How many pages there are. */
  pages: () => Promise<number>
}
const sleep = (time: number) => new Promise((done) => setTimeout(done, time))
/** How Android asks whether an app may see the screen. */
const CASTING = /recording or casting with/i
const CODE = /\b[0-9]{4}-[0-9A-Z]{3}-[0-9A-Z]{3}\b/

/** Scans the code that the camera sees. */
export async function scan({ PACKAGE, adb, until, step, shot, open, attach }: Tools, code: string) {
  step('scans the code of another device')
  adb('shell', 'am', 'force-stop', PACKAGE)
  adb('shell', 'pm', 'grant', PACKAGE, 'android.permission.CAMERA')
  await open()
  // Right after its start, Android applies the colours of the wallpaper, and
  // replaces every window for that.
  await sleep(15_000)
  const page = await attach()
  for (const name of ['Receive', 'Scan'])
    await until(`the button ${name}`, () => page.run(`(() => {
      const it = [...document.querySelectorAll('main button')].find((it) => (it.getAttribute('aria-label') ?? it.innerText).trim().startsWith('${name}'))
      it?.click()
      return !!it
    })()`))
  // Nobody waits there, but it was tried like a code that was typed.
  await until('the answer to the code', () => page.run(`document.querySelector('main input')?.value === '${code}' && !!document.querySelector('main [role=alert]')`))
  shot('phone-scanned')
  page.close()
}

/** Writes to the log of Android why the page of a terminal goes away. */
const WATCH = `(() => {
  const tell = (it) => console.warn('watch ' + location.pathname + ' ' + Math.round(performance.now()) + ': ' + it)
  tell('starts, entries: ' + history.length)
  navigation.addEventListener('navigate', (it) => tell(['navigate', it.navigationType, it.destination.url, it.destination.index, it.userInitiated].join(' ')))
  for (const name of ['popstate', 'pagehide', 'click', 'keydown', 'focusin', 'focusout'])
    addEventListener(name, (it) => tell([name, it.target?.tagName, it.isTrusted, document.hasFocus()].join(' ')), true)
  for (const name of ['back', 'go'])
    Object.defineProperty(history, name, { value: (...rest) => { tell(name + new Error().stack); History.prototype[name].apply(history, rest) } })
})()`

export async function phone(tools: Tools, camera: boolean) {
  const { PACKAGE, work, adb, until, step, shot, tap, answer, command, clipboard, seeing, pretendedTv, becomeFull, open, attach, pages } = tools
  let page = await attach()
  const shell = (...rest: string[]) => adb('shell', ...rest)
  const key = (name: string) => shell('input', 'keyevent', name)
  const show = () => shell('am', 'start', '-W', '-n', `${PACKAGE}/.MainActivity`)
  const title = (text: string, time?: number) =>
    until(`the title ${text}`, () => page.run(`document.querySelector('main h1')?.innerText.toLowerCase() === ${JSON.stringify(text.toLowerCase())}`), time)
  /** Taps something in the page, by its words or by what TalkBack reads. */
  const press = (name: string) =>
    until(`the button ${name}`, () => page.run(`(() => {
      const said = (it) => (it.getAttribute('aria-label') ?? it.innerText).trim().toLowerCase()
      const it = [...document.querySelectorAll('main button')].filter((it) => !it.disabled).find((it) => said(it).startsWith(${JSON.stringify(name.toLowerCase())}))
      it?.click()
      return !!it
    })()`))
  const session = async (test: (it: any) => boolean) => (await page.invoke('overview')).sessions.find(test)
  const screen = () => {
    shell('uiautomator', 'dump', '/sdcard/window.xml')
    return shell('cat', '/sdcard/window.xml')
  }
  /** Notifications of this app, as Android has them. */
  const notices = () =>
    shell('dumpsys', 'notification', '--noredact')
      .split(/NotificationRecord\(/).slice(1).filter((it) => it.includes(`pkg=${PACKAGE}`))
  const notice = (text: string) => until(`the notification ${text}`, () => notices().find((it) => it.includes(text)))
  const service = () => /isForeground=true/.test(shell('dumpsys', 'activity', 'services', PACKAGE))
  const code = (it: Command) => until('a code', () => it.said.match(CODE)?.[0])
  const says = (it: Command, text: string, time?: number) =>
    until(`the command to say ${text}`, () => {
      assert(it.ended === undefined || it.said.includes(text), `it ended: ${it.said}`)
      return it.said.includes(text)
    }, time)
  const type = async (it: Command, text: string) => {
    // An answer that comes faster than anybody can read does not count.
    await sleep(1300)
    it.child.stdin!.write(`${text}\n`)
  }
  const touchField = async () => {
    const field = await until('the field', () =>
      screen().match(/class="android.widget.EditText"[^>]*bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"/)?.slice(1).map(Number))
    shell('input', 'tap', String((field[0]! + field[2]!) >> 1), String((field[1]! + field[3]!) >> 1))
    await until('the cursor in the field', () => page.run(`document.activeElement?.tagName === 'INPUT'`))
  }
  const typeCode = async (it: string) => {
    await touchField()
    shell('input', 'text', it.replaceAll('-', '').toLowerCase())
    await until('the code', () => page.run(`document.querySelector('main input').value === ${JSON.stringify(it)}`))
  }
  /** While the screen is shown elsewhere, there is a second display, without any window. */
  const isAway = () => !shell('dumpsys', 'window').match(/mCurrentFocus=.*/g)?.some((it) => it.includes(PACKAGE))
  const home = async () => {
    await page.run(`history.state.depth && history.go(-history.state.depth)`)
    await title('Punch')
  }

  const pid = () => {
    try {
      return shell('pidof', PACKAGE).trim()
    } catch {
      return ''
    }
  }
  /** Swipes the app away in the list of recent apps. */
  const throwAway = () => {
    const task = shell('am', 'stack', 'list').match(new RegExp(`taskId=(\\d+): ${PACKAGE}`))?.[1]
    assert(task, 'no task')
    page.close()
    shell('am', 'stack', 'remove', task)
  }
  /** Offers a file to the phone, and says yes there, after the notification. */
  const offer = async (file: string) => {
    const sender = command('pc', 'send', file, '--to', device!.phone)
    await notice('sends you a file')
    assert(isAway(), 'the app came to the front by itself')
    await open()
    page = await attach()
    await answer('Accept')
    await until('the end of the command', () => sender.ended !== undefined, 120_000).catch((error) => { throw new Error(`${error.message}. It said: ${sender.said}`) })
    assert.equal(sender.ended, 0, sender.said)
    // The page goes there by itself, which would undo what comes next.
    await title('Received')
  }

  let other: Command | undefined
  let host: Command | undefined
  let device: { id: string; name: string; phone: string } | undefined
  /** One that fails does not hide what the others would find. */
  const failed: string[] = []
  const part = async (name: string, test: () => Promise<void>) => {
    step(`phone: ${name}`)
    try {
      await test()
    } catch (error) {
      failed.push(name)
      console.error(error)
      let shown = ''
      try {
        shown = screen()
        console.error(`on the phone: ${[...shown.matchAll(/(?:text|content-desc)="([^"]+)"/g)].map((it) => it[1]).join(' | ')}`)
      } catch {
        // The tool that reads the screen fails now and then.
      }
      shot(`failed-${failed.length}`)
      shell('cmd', 'statusbar', 'collapse')
      shell('settings', 'put', 'system', 'font_scale', '1.0')
      shell('wm', 'user-rotation', 'lock', '0')
      // A question of Android stays, even without the app, and covers what comes next.
      if (CASTING.test(shown)) key('KEYCODE_BACK')
      page.close()
      // It may still have a terminal open, and would be busy for the next part.
      host?.child.kill()
      host = undefined
      shell('am', 'force-stop', PACKAGE)
      await sleep(1000)
      await open()
      page = await attach()
    }
  }

  await part('what TalkBack reads on the first screen', async () => {
    await home()
    const read = await until('the first screen', () => {
      const it = screen()
      return it.includes('Receive') && it
    })
    for (const name of ['Send', 'Receive', 'Terminal', 'Ports', 'Chat', 'Home', 'Devices', 'History', 'Settings'])
      assert.match(read, new RegExp(`(text|content-desc)="${name}`), name)
    shot('phone-home')
  })

  await part('a finger feels buttons until somebody turns that off', async () => {
    // Android lists what vibrated, also if there is nothing in the phone that can.
    const felt = () => {
      const all = shell('dumpsys', 'vibrator_manager').split('\n').filter((it) => it.includes(PACKAGE) && /performHapticFeedback|HAPTIC|touch/i.test(it))
      return all.length ? all.join('\n') : ''
    }
    await home()
    await tap('Devices')
    await title('Devices')
    await sleep(1000)
    const first = felt()
    if (!first) return step('  this Android does not say what vibrated, so nothing was tested here')
    await page.invoke('change_settings', { change: { haptics: { animations: false, touchpad: true, scrolling: true, remote: true } } })
    const before = felt()
    await tap('History')
    await title('History')
    await sleep(1000)
    assert.equal(felt(), before, 'it vibrated although that was off')
    await page.invoke('change_settings', { change: { haptics: { animations: true, touchpad: true, scrolling: true, remote: true } } })
    await tap('Devices')
    await title('Devices')
    await until('that it can be felt again', () => felt() !== before)
    await home()
  })

  await part('back goes back, and leaves the app without ending it', async () => {
    await page.run('window.marker = 1')
    // Android ignores steps that no finger made.
    await tap('Devices')
    await title('Devices')
    await tap('Pair a device')
    await title('Pair a device')
    key('KEYCODE_BACK')
    await title('Devices')
    key('KEYCODE_BACK')
    await title('Punch')
    key('KEYCODE_BACK')
    await until('the launcher', isAway)
    show()
    await title('Punch')
    assert.equal(await page.run('window.marker'), 1)
  })

  await part('the keyboard covers nothing, and large text fits', async () => {
    await press('Receive')
    await title('Receive')
    await page.run('window.marker = 1')
    const height = await page.run('innerHeight')
    await touchField()
    await until('the keyboard', () => page.run(`innerHeight < ${height} - 100`))
    shot('phone-keyboard')
    assert(await page.run(`[...document.querySelectorAll('.foot button')].every((it) => it.getBoundingClientRect().bottom <= innerHeight + 1)`))
    key('KEYCODE_BACK')
    await until('no keyboard', () => page.run(`innerHeight === ${height}`))
    await title('Receive')
    shell('settings', 'put', 'system', 'font_scale', '2.0')
    await until('large text', () => page.run(`document.documentElement.classList.contains('big')`))
    assert(await page.run('document.documentElement.scrollWidth <= innerWidth'))
    shot('phone-large-receive')
    await home()
    shot('phone-large-home')
    assert.equal(await page.run('window.marker'), 1, 'the page was loaded again')
  })

  await part('new colours of the system replace the window, and no page stays behind', async () => {
    await page.run('window.before = true')
    const colours = (value: string) =>
      shell(`settings put secure theme_customization_overlay_packages '{"android.theme.customization.color_source":"preset","android.theme.customization.system_palette":"${value}","android.theme.customization.accent_color":"${value}"}'`)
    colours('B52A2A')
    await sleep(15_000)
    page.close()
    page = await attach()
    if (await page.run('window.before === true')) console.log('  this Android kept the window')
    assert.equal(await pages(), 1)
    await home()
    assert((await page.invoke('settings')).server, 'the new page gets no answers')
  })

  await part('a page never gets the camera', async () => {
    // The app has the permission here, which is when a page could try.
    const tried = `navigator.mediaDevices.getUserMedia({ video: true }).then(() => 'allowed', (it) => it.name)`
    assert.equal(await page.run(tried), 'NotAllowedError')
    // A field for a photo or a video goes another way, through a real tap.
    for (const kind of ['image', 'video']) {
      await page.run(`(() => {
        const it = Object.assign(document.createElement('input'), { type: 'file', accept: '${kind}/*', id: 'spy' })
        it.setAttribute('capture', '')
        it.style = 'position: fixed; inset: 0; z-index: 9; width: 100vw; height: 100vh'
        window.spied = ''
        it.addEventListener('click', () => (window.spied += 'tapped '))
        it.addEventListener('change', () => (window.spied += 'got ' + it.files.length))
        it.addEventListener('cancel', () => (window.spied += 'nothing'))
        document.body.append(it)
      })()`)
      await sleep(500)
      shell('input', 'tap', '500', '1000')
      await until('the tap', () => page.run(`window.spied.startsWith('tapped')`))
      await sleep(2000)
      const front = shell('dumpsys', 'window').match(/mCurrentFocus=.*/)?.[0] ?? ''
      assert(front.includes(`${PACKAGE}/`), front)
      assert(!(await page.run('window.spied')).includes('got'))
      await page.run(`document.getElementById('spy').remove()`)
    }
  })

  if (camera) {
    await part('does not open what a strange QR code says', async () => {
      await home()
      await press('Receive')
      await title('Receive')
      await press('Scan')
      // The camera sees a link that only contains a code.
      await until('the words about another code', () => screen().includes('This is not a code of Punch'))
      shot('phone-scan-other')
      await tap('Type it instead')
      await title('Receive')
      assert.equal(await page.run(`document.querySelector('main input').value`), '')
      await home()
    })
  }

  await part('without permission for the camera, typing still works', async () => {
    page.close()
    shell('pm', 'revoke', PACKAGE, 'android.permission.CAMERA')
    await sleep(1000)
    await open()
    page = await attach()
    await press('Receive')
    await title('Receive')
    await press('Scan')
    await until('the reason', () => screen().includes('Punch needs the camera'))
    shot('phone-scan-why')
    await tap('Continue')
    await tap('Don.t allow')
    await until('the reason again', () => screen().includes('Punch needs the camera'))
    await tap('Continue')
    await tap('Don.t allow.*')
    await until('the words about the settings', () => screen().includes('Punch may not use the camera'))
    shot('phone-scan-denied')
    key('KEYCODE_BACK')
    await title('Receive')
    await typeCode('7421-K7M-Q2X')
    await home()
    page.close()
    shell('pm', 'grant', PACKAGE, 'android.permission.CAMERA')
    await sleep(1000)
    await open()
    page = await attach()
  })

  await part('a question in large text keeps its buttons', async () => {
    mkdirSync(join(work, 'risk'))
    // The fonts of Punch do not have the other scripts, but Android has.
    const name = 'Фото 写真 फ़ोटो setup.exe'
    writeFileSync(join(work, 'risk', name), randomBytes(5000))
    const risky = command('one', 'send', join(work, 'risk', name))
    await press('Receive')
    await title('Receive')
    await typeCode(await code(risky))
    await press('Continue')
    await title('Punch asks you')
    await until('the dialog', () => screen().includes(name))
    shot('phone-large-question')
    shell('input', 'swipe', '500', '1900', '500', '500', '200')
    await tap('Decline')
    await title('Not received')
    await press('Finished')
    await title('Punch')
    shell('settings', 'put', 'system', 'font_scale', '1.0')
    await until('normal text', () => page.run(`!document.documentElement.classList.contains('big')`))
  })

  await part('a chat goes on in the background, with a notification', async () => {
    await press('Chat')
    await title('Chat')
    await press('Get a code')
    await title('Your code')
    shot('phone-code')
    const own = (await session((it) => it.state.is === 'code')).state.code
    other = command('one', 'connect', own)
    await until('the chat', () => session((it) => it.kind === 'chat' && it.state.is === 'running'))
    await notice('Chat')
    assert(service(), 'no foreground service')
    key('KEYCODE_HOME')
    // Longer than the app is allowed to go on without a reason.
    await sleep(30_000)
    other!.child.stdin!.write('are you there\n')
    await until('the message', () => page.run(`document.body.innerText.includes('are you there')`))
    assert.equal(notices().some((it) => it.includes('are you there') || CODE.test(it)), false)
    shell('cmd', 'statusbar', 'expand-notifications')
    await sleep(1500)
    shot('phone-notification')
    shell('cmd', 'statusbar', 'collapse')
  })

  await part('a large file arrives while the app is in the background', async () => {
    show()
    await title('Chat')
    await home()
    const large = randomBytes(1 << 20)
    const file = join(work, 'risk', 'large.bin')
    writeFileSync(file, Buffer.concat(Array(200).fill(large)))
    const sender = command('two', 'send', file)
    const receiving = await page.invoke('open_code', { code: await code(sender) })
    await answer('Accept')
    await until('the transfer', async () => (await session((it) => it.id === receiving))?.state.is === 'running')
    key('KEYCODE_HOME')
    const done = await until('the file', async () => {
      const it = await session((it) => it.id === receiving)
      assert.notEqual(it.state.is, 'failed', JSON.stringify(it.state))
      return it.state.is === 'done' && it
    }, 180_000)
    const sum = shell('sha256sum', `/sdcard/Download/Punch/${done.saved[0]}`).split(' ')[0]
    assert.equal(sum, execFileSync('sha256sum', [file], { encoding: 'utf8' }).split(' ')[0])
    shell('rm', `/sdcard/Download/Punch/${done.saved[0]}`)
  })

  await part('a file continues with the same code after the app was ended', async () => {
    const file = join(work, 'risk', 'large.bin')
    show()
    await home()
    const sender = command('two', 'send', file)
    const used = await code(sender)
    const first = await page.invoke('open_code', { code: used })
    await answer('Accept')
    const before = await until('a part of the file', async () => {
      const it = await session((it) => it.id === first)
      assert.equal(sender.ended, undefined, 'it was too fast to end it in between')
      return it?.progress?.done > 20_000_000 && it.progress.done
    })
    page.close()
    shell('am', 'force-stop', PACKAGE)
    await says(sender, 'The code still works', 180_000)
    await open()
    page = await attach()
    const second = await page.invoke('open_code', { code: used })
    await answer('Accept')
    const start = await until('the first progress', async () => (await session((it) => it.id === second))?.progress?.done)
    step(`  it had ${before} bytes, and went on with ${start}`)
    const done = await until('the file', async () => {
      const it = await session((it) => it.id === second)
      assert.notEqual(it.state.is, 'failed', JSON.stringify(it.state))
      return it.state.is === 'done' && it
    }, 180_000)
    const sum = shell('sha256sum', `/sdcard/Download/Punch/${done.saved[0]}`).split(' ')[0]
    assert.equal(sum, execFileSync('sha256sum', [file], { encoding: 'utf8' }).split(' ')[0])
    shell('rm', `/sdcard/Download/Punch/${done.saved[0]}`)
    // The next part stops something that runs.
    await page.invoke('chat', { with: { with: 'code' } })
    const own = await until('a code', async () => (await session((it) => it.state.is === 'code'))?.state.code)
    other = command('one', 'connect', own)
    await until('the chat', () => session((it) => it.kind === 'chat' && it.state.is === 'running'))
    await notice('Chat')
  })

  await part('a whole folder arrives in Downloads, beside one of the same name', async () => {
    const trip = join(work, 'risk', 'trip')
    mkdirSync(join(trip, 'photos', 'nothing'), { recursive: true })
    const parts = { 'photos/a.jpg': randomBytes(3_000_000), 'photos/.hidden': randomBytes(10), 'b.txt': Buffer.from('hello') }
    for (const [name, content] of Object.entries(parts)) writeFileSync(join(trip, name), content)
    for (const name of ['trip', 'trip (2)']) {
      const sender = command('two', 'send', trip)
      const receiving = await page.invoke('open_code', { code: await code(sender) })
      await answer('Accept')
      const done = await until('the folder', async () => {
        const it = await session((it) => it.id === receiving)
        assert.notEqual(it.state.is, 'failed', JSON.stringify(it.state))
        return it.state.is === 'done' && it
      }, 60_000)
      assert.deepEqual(done.saved, [name])
      for (const [file, content] of Object.entries(parts)) {
        const sum = shell(`sha256sum '/sdcard/Download/Punch/${name}/${file}'`).split(' ')[0]
        assert.equal(sum, createHash('sha256').update(content).digest('hex'), file)
      }
      shell(`test -d '/sdcard/Download/Punch/${name}/photos/nothing'`)
    }
    assert.equal(shell('ls', '-a', '/sdcard/Download/Punch').includes('.arriving'), false)
  })

  await part('a whole folder is chosen in the dialog of the system, and sent', async () => {
    show()
    await home()
    await press('Send')
    await title('Send')
    await press('A folder')
    // Android opens where somebody was last, so this goes there from the top.
    await until('the dialog', () => screen().includes('documentsui'))
    shot('phone-folder')
    if (!screen().includes('text="trip"')) {
      if (!screen().includes('text="Punch"')) await tap('Download')
      await tap('Punch')
    }
    await tap('trip')
    await tap('USE THIS FOLDER')
    await tap('ALLOW')
    await title('Send 1 folder')
    await until('what is in it', () => page.run(`document.body.innerText.includes('3 files')`))
    const picked = (await page.invoke('overview')).picked
    const sending = await page.invoke('send', { files: [picked[0].id], to: { with: 'code' }, copies: 1 })
    const own = await until('a code', async () => (await session((it) => it.id === sending))?.state.code)
    mkdirSync(join(work, 'folder'), { recursive: true })
    const receiver = command('one', 'receive', own, '--dest', join(work, 'folder'))
    await says(receiver, 'trip')
    await type(receiver, 'yes')
    await until('the end of the command', () => receiver.ended !== undefined, 60_000)
    assert.equal(receiver.ended, 0, receiver.said)
    const [before, after] = [join(work, 'risk', 'trip'), join(work, 'folder', 'trip')]
    execFileSync('diff', ['-r', before, after])
    await home()
  })

  await part('the button in the notification stops what runs', async () => {
    shell('cmd', 'statusbar', 'expand-notifications')
    await tap('Stop')
    await until('the end', async () => !(await page.invoke('overview')).sessions.some((it: any) => it.state.is === 'running'))
    shell('cmd', 'statusbar', 'collapse')
    await until('no service', () => !service())
    await until('no notification', () => notices().length === 0)
    other?.child.kill()
    show()
  })

  await part('pairs with a computer, and gives it a permission', async () => {
    const pairing = command('pc', 'pair')
    await home()
    await press('Devices')
    await press('Pair a device')
    await title('Pair a device')
    await typeCode(await code(pairing))
    await press('Continue')
    await says(pairing, '(yes/no):')
    await type(pairing, 'yes')
    await until('the words', () => screen().includes('They match'))
    shot('phone-words')
    await tap('They match')
    await until('the permissions', () => screen().includes('What may'))
    shot('phone-permissions')
    await tap('Cancel')
    await says(pairing, 'Paired with')
    await title('Paired')
    await press('Open this device')
    await title('Device')
    await press('May send files')
    await tap('Save')
    device = await until('the permission', async () => {
      const [it] = await page.invoke('devices')
      return it?.permissions.includes('files') && { ...it, phone: (await page.invoke('this_device')).name }
    })
    shot('phone-device')
  })

  await part('text comes to the clipboard after a yes, and goes back', async () => {
    const { name, phone } = device!
    const question = (it: Command) =>
      until('the question', () => {
        assert(it.ended === undefined, `it ended: ${it.said}`)
        return screen().includes('sends you text to paste')
      })
    // Two lines, and something that no log may have.
    const secret = `hello-${randomBytes(6).toString('hex')}`
    const text = `${secret}\nüñ 🙂`
    const early = clipboard('pc', 'send', phone, text)
    await until('the end of the command', () => early.ended !== undefined)
    assert.match(early.said, /does not allow that/)
    await home()
    await press('Devices')
    await press(name)
    await title('Device')
    await press('May send you text')
    await tap('Save')
    await until('the permission', async () => (await page.invoke('devices'))[0].permissions.includes('clipboard'))
    // What arrives only opens from a start page.
    await home()
    const sending = clipboard('pc', 'send', phone, text)
    await question(sending)
    assert(!screen().includes(secret), 'the question shows the text')
    assert.match(screen(), /2 lines/)
    shot('phone-text-question')
    await answer('Put on clipboard')
    await until('the end of the command', () => sending.ended !== undefined)
    assert.equal(sending.ended, 0, sending.said)
    await title('Ready to paste')
    shot('phone-text')

    const allowing = command('pc', 'devices', 'allow', phone, 'clipboard')
    await until('an answer', () => allowing.ended !== undefined || allowing.said.includes('(yes/no):'))
    if (allowing.ended === undefined) await type(allowing, 'yes')
    await until('the end of the command', () => allowing.ended === 0)
    const taking = clipboard('pc', 'take')
    await says(taking, 'ready')
    await home()
    await press('Devices')
    await press(name)
    await title('Device')
    await press('Send what you copied')
    await until('the end of the command', () => taking.ended !== undefined, 90_000)
    assert.equal(taking.ended, 0, taking.said)
    assert(taking.said.includes(`took ${JSON.stringify(text)}`), taking.said)
    await title('Sent')
    assert(!adb('logcat', '-d').includes(secret), 'the text is in the log')
    assert(!JSON.stringify(await page.invoke('history')).includes(secret), 'the text is in the history')

    // As long as it may be. Whoever only reads the first 100 characters for a
    // code gets half of the emoji.
    const long = join(work, 'long.txt')
    writeFileSync(long, `${'a'.repeat(99)}🙂`.padEnd(512 * 1024 - 2, 'b'))
    await home()
    const filling = clipboard('pc', 'send', phone, `@${long}`)
    await question(filling)
    await answer('Put on clipboard')
    await until('the end of the command', () => filling.ended !== undefined)
    assert.equal(filling.ended, 0, filling.said)
    await title('Ready to paste')
    await home()
    await press('Receive')
    await press('Paste')
    await until('the answer', () => page.run(`document.body.innerText.includes('There is no code to paste')`))
    await home()
  })

  await part('a link shows where it leads, and another app can share one', async () => {
    const { name, phone } = device!
    const link = 'https://example.org/a?b=c'
    await home()
    const sending = clipboard('pc', 'send', phone, link)
    await until('the question', () => {
      assert(sending.ended === undefined, `it ended: ${sending.said}`)
      return screen().includes('sends you a link')
    })
    assert(screen().includes(link), 'the question does not show the link')
    shot('phone-link-question')
    const browser = !shell('cmd', 'package', 'resolve-activity', '--brief', '-a', 'android.intent.action.VIEW', '-c', 'android.intent.category.BROWSABLE', '-d', 'https://example.org').includes('No activity')
    // Without a browser, only what is on the clipboard can be tested.
    if (browser) await tap('Open it too.*')
    await answer('Take it')
    await until('the end of the command', () => sending.ended !== undefined)
    assert.equal(sending.ended, 0, sending.said)
    if (browser)
      await until('the browser', () => {
        const top = /topResumedActivity=.*/.exec(shell('dumpsys', 'activity', 'activities'))?.[0]
        return top && !top.includes(PACKAGE)
      })
    else step('no browser here, so opening a link was not tested')

    show()
    const taking = clipboard('pc', 'take')
    await says(taking, 'ready')
    shell('am', 'start', '-W', '-n', `${PACKAGE}/.MainActivity`, '-a', 'android.intent.action.SEND', '-t', 'text/plain', '--es', 'android.intent.extra.TEXT', `'${link}'`)
    await title('Send a link')
    shot('phone-link')
    await press(name)
    await until('the end of the command', () => taking.ended !== undefined, 90_000)
    assert.equal(taking.ended, 0, taking.said)
    assert(taking.said.includes(`took ${JSON.stringify(link)}`), taking.said)
    assert.equal((await page.invoke('overview')).offered, null)
    await home()
  })

  await part('a paired computer finds the phone', async () => {
    const { name, phone } = device!
    const volume = () => {
      const said = shell('cmd', 'media_session', 'volume', '--stream', '4', '--get')
      const [, now, most] = said.match(/volume is (\d+) in range \[\d+\.\.(\d+)\]/) ?? assert.fail(said)
      return { now: Number(now), most: Number(most) }
    }
    shell('cmd', 'media_session', 'volume', '--stream', '4', '--set', '3')
    const before = volume()
    assert(before.now < before.most, 'alarms are as loud as they can be already')
    const ring = async () => {
      const it = command('pc', 'devices', 'ring', phone)
      await until('the end of the command', () => it.ended !== undefined)
      return it
    }
    assert.notEqual((await ring()).ended, 0)
    assert(!notices().some((it) => it.includes('Here I am')), 'it rings without the permission')
    await press('Devices')
    await press(name)
    await title('Device')
    await press('May make this phone ring')
    await tap('Save')
    await until('the permission', async () => (await page.invoke('devices'))[0].permissions.includes('find'))
    const rung = await ring()
    assert.equal(rung.ended, 0, rung.said)
    await notice('Here I am')
    assert.equal(volume().now, before.most)
    shell('cmd', 'statusbar', 'expand-notifications')
    await until('the notification on the screen', () => screen().includes('Here I am'))
    shot('phone-rings')
    await tap('stop')
    await until('silence', () => !notices().some((it) => it.includes('Here I am')))
    assert.deepEqual(volume(), before)
    // Somebody here stopped it, so it stays quiet for a while.
    assert.notEqual((await ring()).ended, 0)
    shell('cmd', 'statusbar', 'collapse')
    const showing = command('pc', 'devices', 'show', phone)
    await until('the end of the command', () => showing.ended !== undefined)
    assert.match(showing.said, /Battery: \d+ %/)
    await home()
  })

  await part('a question that comes in the background is only a notification', async () => {
    await home()
    await press('Chat')
    await press('Someone else')
    await title('Your code')
    const waiting = await session((it) => it.state.is === 'code')
    key('KEYCODE_HOME')
    await sleep(12_000)
    const { name } = await page.invoke('this_device')
    const small = join(work, 'risk', 'small.bin')
    writeFileSync(small, randomBytes(2000))
    const asking = command('pc', 'send', small, '--to', name)
    const asked = await notice('sends you a file')
    // One for the locked phone, and one with the names.
    const versions = asked.match(/android\.title=/g)?.length ?? 0
    assert(versions > 1 || /public(Notification|Version)/.test(asked), asked)
    // Android shows it at once, and not among the silent ones.
    assert.match(asked, /importance=4/)
    shell('cmd', 'statusbar', 'expand-notifications')
    await until('the words in the list', () => screen().includes('sends you a file'))
    await sleep(1500)
    shot('phone-asked')
    assert.equal((await session((it) => it.kind === 'receive' && it.state.is === 'question'))?.saved.length, 0)
    await tap('.*sends you a file.*')
    await until('the app with the question', () => screen().includes('small.bin'))
    await until('no notification of a question', () => !notices().some((it) => it.includes('sends you a file')))
    await answer('Decline')
    await until('the answer', () => asking.ended !== undefined)
    await page.invoke('stop', { id: waiting.id })
  })

  /** Opens a terminal, allows it on the computer, and waits until it is there. */
  const terminal = async (listening: Command) => {
    await home()
    await press('Terminal')
    listening.said = ''
    await press(device!.name)
    await says(listening, 'means no:')
    const number = listening.said.match(/type (\S+) to give it a terminal/)![1]!
    await type(listening, number)
    await says(listening, 'HAS A TERMINAL')
    page.close()
    page = await attach()
    await until('the terminal', () => page.run(`!!document.querySelector('.xterm-helper-textarea') && !document.querySelector('.cover')`))
  }

  await part('a terminal of the computer, with the keys that phones do not have', async () => {
    const { name } = await page.invoke('this_device')
    for (const rest of [['devices', 'allow', name, 'terminal'], ['devices', 'terminals', 'on']]) {
      const it = command('pc', ...rest)
      await says(it, '(yes/no):')
      await type(it, 'yes')
      await until('the end of the command', () => it.ended === 0)
    }
    const listening = (host = command('pc', 'listen', '--dest', work))
    await says(listening, 'Ready.')
    const watching = await attach()
    watching.early(WATCH)
    await terminal(listening)
    const shown = (text: string, times = 1) => until(`the terminal to show ${text}`, () => page.run(`document.querySelector('.xterm-rows')?.innerText.split(${JSON.stringify(text)}).length > ${times}`))
    // A script may not open the keyboard, but a finger does.
    const middle = await page.run(`(() => {
      const it = document.querySelector('.screen').getBoundingClientRect()
      return [it.left + it.width / 2, it.top + it.height / 2].map((at) => String(Math.round(at * devicePixelRatio)))
    })()`)
    shell('input', 'tap', ...middle)
    await until('the keyboard', () => /mInputShown=true/.test(shell('dumpsys', 'input_method')))
    await sleep(1000)
    shell('input', 'text', 'echo%spun\\"\\"ch')
    key('KEYCODE_ENTER')
    await shown('punch')
    shot('phone-terminal')
    await press('Up')
    await shown('echo pun""ch', 2)
    await press('Control')
    shell('input', 'text', 'c')
    key('KEYCODE_BACK')
    await sleep(500)
    if (!(await page.run(`!!document.querySelector('[role=alertdialog]')`))) key('KEYCODE_BACK')
    await until('the question before leaving', () => page.run(`!!document.querySelector('[role=alertdialog]')`))
    shot('phone-leave-terminal')
    await press('End terminal')
    await says(listening, 'The terminal is closed')
    watching.close()
    page.close()
    page = await attach()
    await title('Terminal')
  })

  await part('a terminal right after a new start stays open', async () => {
    if (!host) await says((host = command('pc', 'listen', '--dest', work)), 'Ready.')
    const listening = host
    for (let left = 4; left > 0; left -= 1) {
      page.close()
      shell('am', 'force-stop', PACKAGE)
      await sleep(1000)
      await open()
      const watching = await attach()
      page = await attach()
      // To the log of Android, in case the page goes away by itself.
      watching.early(WATCH)
      await terminal(listening)
      if (left % 2) await sleep(3000)
      shell('input', 'text', 'echo%sagain')
      await sleep(2000)
      assert.equal(await page.run('location.pathname'), '/terminal.html', `it went away: ${listening.said}`)
      step(`  the terminal shows: ${await page.run(`document.querySelector('.xterm-rows').innerText.trim()`)}`)
      await press('Stop')
      await says(listening, 'The terminal is closed')
      watching.close()
    }
    page.close()
    page = await attach()
    await title('Terminal')
  })

  await part('uses a port of the computer, until the computer takes the permission away', async () => {
    host?.child.kill()
    const { id, phone } = device!
    const web = createServer((_, response) => response.end('hello from the computer'))
    await new Promise<void>((done) => web.listen(0, '127.0.0.1', done))
    const { port } = web.address() as AddressInfo
    try {
      const allowing = command('pc', 'devices', 'allow', phone, 'ports')
      // It asks nothing if the phone may do that already.
      await until('an answer', () => allowing.ended !== undefined || allowing.said.includes('(yes/no):'))
      if (allowing.ended === undefined) await type(allowing, 'yes')
      await until('the end of the command', () => allowing.ended === 0)
      host = command('pc', 'listen', '--dest', work, '--share', `${port}=${phone}`)
      await says(host, 'Ready.')
      await home()
      await press('Devices')
      await press(device!.name)
      await title('Device')
      await press(`Port ${port}`)
      const local: number = await until('the port on the phone', async () => {
        const it = await session((it) => it.kind === 'use_port' && it.state.is === 'running')
        return it?.port.local_port
      })
      shot('phone-port')
      // The way that the browser of the phone goes.
      adb('forward', 'tcp:18471', `tcp:${local}`)
      const load = async () => (await fetch('http://127.0.0.1:18471/', { signal: AbortSignal.timeout(5000) })).text()
      assert.equal(await until('the page of the computer', load), 'hello from the computer')
      await until('the amount', async () => (await session((it) => it.kind === 'use_port' && it.state.is === 'running'))?.traffic > 20)

      // With a name, one tap opens it again, at the same address.
      await page.run(`[...document.querySelectorAll('main summary')].find((it) => it.innerText.startsWith('Open it often')).click()`)
      await touchField()
      shell('input', 'text', 'Jellyfin')
      await until('all of the name', () => page.run(`document.activeElement.value === 'Jellyfin'`))
      await press('Save')
      await until('the name', () => page.run(`document.body.innerText.includes('Saved as Jellyfin')`))
      shot('phone-port-saved')
      await press('Stop')
      await until('the end of the port', async () => !(await session((it) => it.kind === 'use_port' && it.state.is === 'running')))
      await home()
      await press('Ports')
      await press('Jellyfin')
      const again = await until('the port again', async () => await session((it) => it.kind === 'use_port' && it.state.is === 'running'))
      assert.equal(again.port.local_port, local)
      assert.equal(await until('the page of the computer', load), 'hello from the computer')
      const denying = command('pc', 'devices', 'deny', phone, 'ports')
      await until('the end of the command', () => denying.ended === 0)
      await until('the end of the port', async () => !(await session((it) => it.kind === 'use_port' && it.state.is === 'running')))
      await assert.rejects(load())
      await assert.rejects(page.invoke('use_port', { device: id, port: { port, protocol: 'tcp', name: '' }, localPort: null })
        .then((it) => until('the end', async () => {
          const { state } = await session((other) => other.id === it)
          if (state.is === 'failed') throw new Error(state.error.code)
          return state.is === 'running'
        }, 20_000)))
    } finally {
      web.closeAllConnections()
      web.close()
      host?.child.kill()
    }
  })

  /** Lets no UDP arrive on this computer, and so none in the emulator, except for
   * looking up names and addresses. No direct connection works without it. */
  const blocked = async (work: () => Promise<void>) => {
    const rule = ['INPUT', '-p', 'udp', '-m', 'multiport', '!', '--ports', '53,67,68,546,547', '-j', 'DROP']
    const added: string[] = []
    try {
      for (const tool of ['iptables', 'ip6tables']) {
        execFileSync('sudo', ['-n', tool, '-I', ...rule])
        added.push(tool)
      }
      await work()
    } finally {
      for (const tool of added) spawnSync('sudo', ['-n', tool, '-D', ...rule], { stdio: 'inherit' })
    }
  }

  const relays = async () => {
    const { phone } = device!
    const large = randomBytes(1_000_000)
    const web = createServer((_, response) => response.end(large))
    await new Promise<void>((done) => web.listen(0, '127.0.0.1', done))
    const { port } = web.address() as AddressInfo
    const strict = async () => (await page.invoke('settings')).direct_only
    const words = () => page.run('document.body.innerText.toLowerCase()')
    const once = 'Use a relay this once'
    /** There is no direct way, and nothing goes another way by itself. */
    const refused = async () => {
      await until('the button for a relay', async () => (await words()).includes(once.toLowerCase()), 120_000)
      assert.match(await words(), /no direct connection/)
    }
    const relayed = (kind: string) =>
      until(`${kind} over the relay`, async () => {
        const it = await session((it) => it.kind === kind && it.state.is === 'running')
        return it?.connection === 'relay' && it
      })
    const openPort = async () => {
      await home()
      await press('Devices')
      await press(device!.name)
      await title('Device')
      await press(`Port ${port}`)
      await refused()
    }
    try {
      const allowing = command('pc', 'devices', 'allow', phone, 'ports')
      await until('an answer', () => allowing.ended !== undefined || allowing.said.includes('(yes/no):'))
      if (allowing.ended === undefined) await type(allowing, 'yes')
      await until('the end of the command', () => allowing.ended === 0)
      const listening = (host = command('pc', 'listen', '--dest', work, '--share', `${port}=${phone}`))
      await says(listening, 'Ready.')
      await home()
      await press('Settings')
      await press('Direct only')
      await until('that it is on', strict)

      await openPort()
      shot('phone-relay-refused')
      await press(once)
      await answer('Do not use it')
      await sleep(2000)
      await refused()
      assert(!(await session((it) => it.kind === 'use_port' && !it.ended)), 'it went on after a no')
      await press(once)
      await until('the question', () => screen().includes('one time?'))
      await sleep(1000)
      shot('phone-relay-question')
      await tap('Use it once')
      const { port: used } = await relayed('use_port')
      adb('forward', 'tcp:18471', `tcp:${used.local_port}`)
      const load = async () => Buffer.from(await (await fetch('http://127.0.0.1:18471/', { signal: AbortSignal.timeout(30_000) })).arrayBuffer())
      assert(large.equals(await until('what the computer has', load, 120_000)), 'it is not the same')
      assert.equal((await relayed('use_port')).connection, 'relay')
      assert.match(await words(), /through a relay/)
      shot('phone-relay')
      assert(await strict(), 'the setting changed')
      await press('Stop')
      // Only that once. Until the old one has ended, its row does nothing.
      await openPort()

      const file = join(work, 'risk', 'relayed.bin')
      writeFileSync(file, large)
      const sending = command('one', 'send', file)
      await home()
      await press('Receive')
      await title('Receive')
      await typeCode(await code(sending))
      await press('Continue')
      const accept = async () => {
        await until('the question about the file', () => screen().includes('relayed.bin'), 120_000)
        await answer('Accept')
      }
      // Nothing looks for a way before the yes.
      await accept()
      await refused()
      assert.equal(sending.ended, undefined, sending.said)
      await press(once)
      await answer('Use it once')
      await accept()
      await until('the end of the command', () => sending.ended !== undefined, 120_000)
      assert.equal(sending.ended, 0, sending.said)
      const received = await until('the file', () => session((it) => it.kind === 'receive' && it.files[0]?.name === 'relayed.bin' && it.state.is === 'done'))
      assert.equal(received.connection, 'relay')
      const there = shell('sha256sum', '/sdcard/Download/Punch/relayed.bin').split(' ')[0]
      assert.equal(there, createHash('sha256').update(large).digest('hex'))

      await home()
      await press('Terminal')
      const allow = async () => {
        await says(listening, 'means no:', 120_000)
        const number = listening.said.match(/type (\S+) to give it a terminal/)![1]!
        listening.said = ''
        await type(listening, number)
      }
      listening.said = ''
      await press(device!.name)
      await allow()
      page.close()
      page = await attach()
      await until('the page of the terminal', () => page.run(`location.pathname === '/terminal.html'`))
      await refused()
      await press(once)
      await answer('Use it once')
      await allow()
      await says(listening, 'HAS A TERMINAL', 120_000)
      page.close()
      page = await attach()
      await until('the terminal', () => page.run(`!!document.querySelector('.xterm-helper-textarea') && !document.querySelector('.cover')`))
      await until('the words about the relay', async () => (await words()).includes('through a relay'))
      await page.run(`document.querySelector('.xterm-helper-textarea').focus()`)
      shell('input', 'text', 'echo%sre\\"\\"layed')
      key('KEYCODE_ENTER')
      await until('the answer of the terminal', () => page.run(`document.querySelector('.xterm-rows').innerText.includes('relayed')`))
      shot('phone-relay-terminal')
      await press('Stop')
      await says(listening, 'The terminal is closed')
      page.close()
      page = await attach()
      await title('Terminal')
      assert(await strict(), 'the setting changed')
    } finally {
      web.closeAllConnections()
      web.close()
      host?.child.kill()
      host = undefined
    }
  }
  if (process.platform === 'linux' && process.env.CI) {
    await part('goes through a public relay once, after a question', () => blocked(relays))
    await part('"Direct only" goes off again after a question', async () => {
      // The part before may have failed early.
      if (!(await page.invoke('settings')).direct_only) return
      await home()
      await press('Settings')
      await press('Direct only')
      await answer('Change')
      await until('that it is off', async () => !(await page.invoke('settings')).direct_only)
      await home()
    })
  } else step('phone: leaves out the relay, which needs a computer whose network it may block')

  await part('the phone takes a permission away, and nothing is asked any more', async () => {
    await home()
    await press('Devices')
    await press(device!.name)
    await title('Device')
    await press('May send files')
    await until('that it is off', async () => !(await page.invoke('devices'))[0].permissions.includes('files'))
    const small = join(work, 'risk', 'small.bin')
    const refused = command('pc', 'send', small, '--to', device!.phone)
    await until('the end of the command', () => refused.ended !== undefined)
    assert.notEqual(refused.ended, 0, refused.said)
    assert(!(await session((it) => it.state.is === 'question')), 'there was a question')
    await press('May send files')
    await tap('Save')
    await until('that it is on', async () => (await page.invoke('devices'))[0].permissions.includes('files'))
  })

  // Everything until here was the basic version, which most people get.
  await part('the basic version neither gives the screen away nor reads notifications', async () => {
    assert.equal((await page.invoke('this_device')).basic, true)
    const known = shell('dumpsys', 'package', PACKAGE)
    for (const it of ['.Fingers', '.Mirror']) assert(!known.includes(PACKAGE + it) && !known.includes(`/${it}`), `it has ${it}`)
    await assert.rejects(page.invoke('ask_notifications', { device: device!.id }))
    await home()
    await press('Devices')
    await press(device!.name)
    await title('Device')
    const text = await page.run('document.body.innerText')
    for (const it of ['Show my notifications', 'This screen']) assert(!text.includes(it), `it offers ${it}`)
    await home()
  })

  await part('a TV shows this phone', async () => {
    const film = join(work, 'tv.h264')
    // For the emulator, this computer is 10.0.2.2.
    const tv = pretendedTv('127.0.0.1:18009', film)
    await says(tv, 'waits')
    shell(`run-as ${PACKAGE} sh -c 'echo 10.0.2.2:18009 > no_backup/punch/test-tv'`)
    try {
      await press('Devices')
      await press('Show on a TV')
      await title('Show on a TV')
      await press('Test TV')
      await until('the question', () => screen().includes('Show this phone on Test TV'))
      // It has no key of Google, so a person has to know that.
      assert(screen().includes('could not prove'), 'it does not warn')
      await answer('Show it')
      await until('the question of Android', () => CASTING.test(screen()))
      shot('phone-tv-android')
      assert(!tv.said.includes('said LAUNCH'), 'the TV started before the yes to Android')
      await tap('(Start|Start now|Share screen|Next)')
      await says(tv, 'picture 1 whole')
      await until('the page of it', () => page.run(`document.body.innerText.includes('shows this phone')`))
      shot('phone-tv-shown')
      // It goes on without Punch in front.
      key('KEYCODE_HOME')
      await until('the launcher', isAway)
      await until('the notification', () => notices().some((it) => it.includes('This phone on Test TV')))
      const count = () => Number(tv.said.match(/picture (\d+)/g)?.at(-1)?.slice(8) ?? 0)
      const before = count()
      shell('cmd', 'statusbar', 'expand-notifications')
      await until('more pictures', () => count() > before + 2)
      shot('phone-tv-notification')
      shell('cmd', 'statusbar', 'collapse')
      show()
      await title('This screen')
      await press('Stop')
      await says(tv, 'over, ')
      await until('that nothing is filmed', () => !shell('dumpsys', 'media_projection').includes(PACKAGE), 20_000)
      assert((await page.invoke('history')).some((it: any) => it.kind === 'tv' && it.guest === 'Test TV'))
    } finally {
      shell(`run-as ${PACKAGE} rm -f no_backup/punch/test-tv`)
      tv.child.kill()
      console.log(`  the TV said at last: ${tv.said.slice(-400)}`)
    }
    await home()
  })

  await part('the full version goes over the basic one, and keeps everything', async () => {
    const before = await page.invoke('this_device')
    page.close()
    becomeFull()
    await open()
    page = await attach()
    await title('Punch')
    assert.deepEqual(await page.invoke('this_device'), { ...before, basic: false })
    assert.deepEqual((await page.invoke('devices')).map((it: any) => it.id), [device!.id])
  })

  await part('a computer sees and uses the screen of this phone', async () => {
    // It was installed with every permission, and then Android does not ask.
    page.close()
    shell('pm', 'revoke', PACKAGE, 'android.permission.RECORD_AUDIO')
    await sleep(1000)
    await open()
    page = await attach()
    await title('Punch')
    await until('the connection', async () => (await page.invoke('overview')).online)
    // Only a person can turn this on, in the settings of Android.
    shell('settings', 'put', 'secure', 'enabled_accessibility_services', `${PACKAGE}/${PACKAGE}.Fingers`)
    shell('settings', 'put', 'secure', 'accessibility_enabled', '1')
    await home()
    await press('Devices')
    await press(device!.name)
    await title('Device')
    await press('May show and use the screen')
    await until('the question', () => screen().includes('What may'))
    shot('phone-screen-permission')
    await tap('Save')
    await until('that it is on', async () => (await page.invoke('devices'))[0].permissions.includes('phone'))
    await home()

    // Android asks as well, and a no there is a no.
    const file = join(work, 'seen')
    const ask = async (audio = false) => {
      const it = seeing('pc', device!.phone, file)
      await answer('Allow this once').catch((error) => { throw new Error(`${error.message}. The computer said: ${it.said}`) })
      if (audio) {
        // Without that, it goes on, and nothing is heard.
        await until('the question for the sound', () => screen().includes('record audio'))
        shot('phone-screen-audio')
        await tap('Don.t allow')
      }
      await until('the question of Android', () => CASTING.test(screen()))
      shot('phone-screen-android')
      return it
    }
    const refused = await ask(true)
    await tap('Cancel')
    await until('the end of it', () => refused.ended !== undefined)
    assert(refused.said.includes('Declined') && !refused.said.includes('picture'), refused.said)
    // After a no, the phone asks nothing for half a minute.
    await sleep(31_000)

    shell('pm', 'grant', PACKAGE, 'android.permission.RECORD_AUDIO')
    const seen = await ask()
    await tap('(Start|Start now|Share screen|Next)')
    await says(seen, 'whole')
    await until('the page of it', () => page.run(`document.body.innerText.includes('sees this screen')`))
    // Reading the screen for this test turns everything off that may touch it.
    await says(seen, 'touches true')
    shot('phone-screen-shown')
    /** One that fails does not hide what the others would find here either. */
    const wrong: string[] = []
    const look = async (what: string, test: () => Promise<void>) => {
      try {
        await test()
        console.log(`  ${what}: yes`)
      } catch (error) {
        wrong.push(what)
        console.error(`  ${what}: no,`, error, `\n  the computer said at last: ${seen.said.slice(-800)}`)
        shot(`failed-screen-${wrong.length}`)
        shell('wm', 'user-rotation', 'lock', '0')
      }
    }
    /** What it says last counts. Reading the screen turns the touches off for a moment. */
    const usable = () =>
      until('that it can be touched', () => {
        const last = seen.said.split('\n').findLast((it) => it.startsWith('now '))
        return last?.includes('paused false, touches true')
      })
    /** Where the page is, because it does not go behind the bars of Android. */
    const frame = async () => {
      const box = await until('the page on the screen', () =>
        screen().match(/class="android\.webkit\.WebView"[^>]*bounds="\[(\d+),(\d+)\]\[(\d+),(\d+)\]"/)?.slice(1).map(Number))
      const size = shell('wm', 'size').match(/(\d+)x(\d+)\s*$/)!.slice(1).map(Number)
      await sleep(1500)
      await usable()
      const [left, top, right, bottom] = box as [number, number, number, number]
      const sides = [Math.min(...size), Math.max(...size)]
      const [width, height] = (right - left > bottom - top ? sides.toReversed() : sides) as [number, number]
      console.log(`  the page is at ${box} of ${width} x ${height}`)
      return { left: left / width, top: top / height, width: (right - left) / width, height: (bottom - top) / height }
    }
    const act = (it: object | string) => void seen.child.stdin!.write(`${typeof it === 'string' ? it : JSON.stringify(it)}\n`)
    const wholes = () => seen.said.match(/, whole/g)?.length ?? 0

    await look('a whole picture comes while nothing moves', async () => {
      act({ do: 'key', key: 'home' })
      await until('the launcher', isAway)
      await sleep(3000)
      const before = wholes()
      act('whole')
      await until('a whole picture', () => wholes() > before, 10_000)
      await sleep(1000)
    })
    shot('phone-screen-real')
    const arrived = () => {
      const packed = readFileSync(file)
      const all: Buffer[] = []
      for (let at = 0; at + 4 <= packed.length;) {
        const length = packed.readUInt32BE(at)
        all.push(packed.subarray(at + 4, at + 4 + length))
        at += 4 + length
      }
      return all
    }
    const all = arrived()
    const last = all.findLast((it) => it[0] === 1)!
    writeFileSync(join(work, 'whole.h264'), last.subarray(5))
    console.log(`  ${all.length} pieces, the last whole one ${last.readUInt16BE(1)} x ${last.readUInt16BE(3)} with ${last.length >> 10} KB`)
    // The web view of the phone can show it again, as the computer would.
    const again = await page.run(`(async () => {
      if (!('VideoDecoder' in window)) return 'no decoder here'
      const data = Uint8Array.from(atob('${last.subarray(5).toString('base64')}'), (it) => it.charCodeAt(0))
      const at = data.findIndex((_, it) => !data[it] && !data[it + 1] && data[it + 2] === 1 && (data[it + 3] & 31) === 7)
      const codec = 'avc1.' + [...data.subarray(at + 4, at + 7)].map((it) => it.toString(16).padStart(2, '0')).join('')
      const canvas = document.createElement('canvas')
      let wrong
      const decoder = new VideoDecoder({
        output: (it) => {
          Object.assign(canvas, { width: it.displayWidth, height: it.displayHeight })
          canvas.getContext('2d').drawImage(it, 0, 0)
          it.close()
        },
        error: (it) => (wrong = it),
      })
      decoder.configure({ codec, optimizeForLatency: true })
      decoder.decode(new EncodedVideoChunk({ type: 'key', timestamp: 0, data }))
      await decoder.flush().catch((it) => (wrong ??= it))
      if (wrong) return String(wrong)
      return canvas.toDataURL('image/png')
    })()`)
    if (again.startsWith('data:')) tools.keep('phone-screen-seen', Buffer.from(again.split(',')[1], 'base64'))
    else console.log(`  not shown again: ${again}`)

    // A finger on the computer opens a page here, and keys write in a field.
    show()
    await until('the app', () => !isAway())
    await home()
    let at = await frame()
    const point = async (what: string) => {
      const { x, y } = await until(what, () => page.run(`(() => {
        const it = [...document.querySelectorAll('main button, main input')].find((it) => (it.getAttribute('aria-label') ?? it.innerText).trim().startsWith('${what}') || it.tagName === '${what}')
        it?.scrollIntoView({ block: 'center' })
        const box = it?.getBoundingClientRect()
        return box && { x: (box.x + box.width / 2) / innerWidth, y: (box.y + box.height / 2) / innerHeight }
      })()`))
      return { x: Math.round((at.left + x * at.width) * 65535), y: Math.round((at.top + y * at.height) * 65535) }
    }
    const touch = async (what: string) => {
      const to = await point(what)
      act({ do: 'touch', phase: 'down', ...to })
      act({ do: 'touch', phase: 'up', ...to })
    }
    await look('the computer touches and types', async () => {
      await sleep(1000)
      await touch('Receive')
      await until('the page for a code', () => page.run(`!!document.querySelector('main input')`), 20_000)
      await sleep(1000)
      await touch('INPUT')
      await until('the cursor in the field', () => page.run(`document.activeElement?.tagName === 'INPUT'`), 20_000)
      await sleep(1500)
      act({ do: 'type', text: '7421k7' })
      await until('what was typed', () => page.run(`document.querySelector('main input').value.startsWith('7421-K7')`), 20_000)
      act({ do: 'key', key: 'backspace' })
      await until('that one is gone', () => page.run(`!document.querySelector('main input').value.includes('7421-K7')`), 20_000)
    })

    // What apps play arrives, here a tone of the page. No page gets the
    // microphone, although the app may record now.
    await look('no page gets the microphone', async () => {
      const microphone = await page.run(`navigator.mediaDevices?.getUserMedia({ audio: true }).then(() => 'it has it', (it) => it.name) ?? 'NotAllowedError'`)
      assert.equal(microphone, 'NotAllowedError')
    })
    await look('what apps play is heard', async () => {
      const quiet = arrived().length
      const state = await page.run(`(async () => {
        const sound = (window.tone = new AudioContext())
        const tone = sound.createOscillator()
        tone.frequency.value = 1000
        tone.connect(sound.destination)
        tone.start()
        await Promise.race([sound.resume(), new Promise((done) => setTimeout(done, 3000))])
        return sound.state
      })()`)
      console.log(`  the sound of the page is ${state}`)
      const loud = () => arrived().slice(quiet).filter((it) => it[0] === 2 && it.length > 40)
      await until('the tone', () => loud().length > 100, 20_000)
      // Opus again, as the computer would play it.
      const pieces = loud().slice(50, 100).map((it) => it.subarray(1).toString('base64'))
      const pitch = await page.run(`(async () => {
        await tone.close()
        if (!('AudioDecoder' in window)) return 'no decoder here'
        let [turns, count, before, wrong] = [0, 0, 0]
        const decoder = new AudioDecoder({
          output: (it) => {
            const values = new Float32Array(it.numberOfFrames)
            it.copyTo(values, { planeIndex: 0, format: 'f32-planar' })
            for (const value of values) {
              if (before < 0 && value >= 0) turns += 1
              before = value
            }
            count += it.numberOfFrames
            it.close()
          },
          error: (it) => (wrong = it),
        })
        decoder.configure({ codec: 'opus', sampleRate: 48000, numberOfChannels: 2 })
        for (const [at, piece] of ${JSON.stringify(pieces)}.entries())
          decoder.decode(new EncodedAudioChunk({ type: 'key', timestamp: at * 20000, data: Uint8Array.from(atob(piece), (it) => it.charCodeAt(0)) }))
        await decoder.flush().catch((it) => (wrong ??= it))
        return wrong ? String(wrong) : Math.round((turns * 48000) / count)
      })()`)
      console.log(`  the tone has ${pitch} Hz`)
      if (pitch !== 'no decoder here') assert(Math.abs(pitch - 1000) < 30, `${pitch} Hz`)
    })

    // Turned on its side, the picture turns too, and a finger still lands right.
    await look('the picture turns with the phone', async () => {
      shell('wm', 'user-rotation', 'lock', '1')
      const isWide = () => {
        const it = arrived().findLast((it) => it[0]! < 2)!
        return it.readUInt16BE(1) > it.readUInt16BE(3)
      }
      await until('a wide picture', isWide, 20_000)
      await home()
      await sleep(2000)
      at = await frame()
      await touch('Receive')
      await until('the page for a code again', () => page.run(`!!document.querySelector('main input')`), 20_000)
      shell('wm', 'user-rotation', 'lock', '0')
      await until('a high picture', () => !isWide(), 20_000)
      await home()
      await sleep(2000)
    })

    // No other device may answer a question of Punch.
    await look('nothing can be touched during a question', async () => {
      void page.invoke('ask_permissions', { device: device!.id, wanted: ['tv'] }).catch(() => {})
      await says(seen, 'paused true')
      act({ do: 'key', key: 'home' })
      await sleep(2500)
      assert(!isAway(), 'it can be used during a question')
      await answer('Cancel')
      await usable()
    })

    const films = () => shell('dumpsys', 'media_projection')
    const filming = films()
    const shown = await session((it) => it.kind === 'hosted_phone' && it.state.is === 'running')
    await page.invoke('stop', { id: shown.id })
    await says(seen, 'over')
    await look('nothing is filmed after the end', async () => {
      assert(filming.includes(PACKAGE), `Android did not say that it is filmed: ${filming}`)
      await until('that nothing is filmed', () => !films().includes(PACKAGE), 20_000).catch((error) => { throw new Error(`${error.message}: ${films()}`) })
    })

    // Locking the phone ends it too.
    const locked = await ask()
    await tap('(Start|Start now|Share screen|Next)')
    await says(locked, 'whole')
    key('KEYCODE_SLEEP')
    await says(locked, 'over')
    key('KEYCODE_WAKEUP')
    shell('wm', 'dismiss-keyguard')
    shell('settings', 'delete', 'secure', 'enabled_accessibility_services')
    show()
    await home()
    assert.deepEqual(wrong, [])
  })

  await part('without permission for notifications, it still works', async () => {
    page.close()
    shell('pm', 'revoke', PACKAGE, 'android.permission.POST_NOTIFICATIONS')
    await sleep(1000)
    await open()
    page = await attach()
    await title('Punch')
    await page.invoke('chat', { with: { with: 'code' } })
    await tap('Don.t allow')
    await until('the service', service)
    await sleep(1500)
    shot('phone-without-notifications')
  })

  await part('throwing the app away ends all of it', async () => {
    throwAway()
    await until('the end of the app', () => !pid())
    await sleep(1000)
    assert.equal(notices().length, 0)
    await open()
    page = await attach()
    await title('Punch')
    assert.equal((await page.invoke('overview')).sessions.length, 0)
    // A terminal that did not end by itself is not in there.
    if (!failed.length) assert((await page.invoke('history')).some((it: any) => it.kind === 'terminal'))
    host?.child.kill()
    page.close()
  })

  await part('opened by "Share", going back does not end it', async () => {
    shell('am', 'force-stop', PACKAGE)
    await sleep(1000)
    await open(false)
    page = await attach()
    await title('Punch')
    await page.run('window.marker = 2')
    key('KEYCODE_BACK')
    await until('the launcher', isAway)
    await sleep(1000)
    show()
    await title('Punch')
    assert.equal(await page.run('window.marker'), 2)
    page.close()
  })

  const reach = async () => (await page.invoke('reach')).on
  const small = join(work, 'risk', 'small.bin')
  const arrived = () => {
    // It has this name, or one with a number.
    const all = shell('ls', '-t', '/sdcard/Download/Punch').split('\n').map((it) => it.trim())
    return all.filter((it) => it.startsWith('small'))
  }

  await part('staying reachable is off, and turning it on asks', async () => {
    shell('pm', 'grant', PACKAGE, 'android.permission.POST_NOTIFICATIONS')
    await open()
    page = await attach()
    assert.equal(await reach(), false)
    await home()
    await press('Settings')
    await title('Settings')
    await press('Stay reachable')
    await until('the question', () => screen().includes('while Punch is closed'))
    shot('phone-reach-question')
    await tap('Only while open')
    await until('the switch', () => page.run(`document.querySelector('[role=switch][aria-label="Stay reachable"]:enabled')?.ariaChecked === 'false'`))
    assert.equal(await reach(), false)
    assert.equal(service(), false)
    await press('Stay reachable')
    await answer('Stay reachable')
    await until('the switch', () => page.run(`document.querySelector('[role=switch][aria-label="Stay reachable"]')?.ariaChecked === 'true'`))
    await notice('Punch stays reachable')
    await notice('Paired devices can reach this phone')
    assert(service(), 'no foreground service')
    shot('phone-reach')
  })

  await part('without a window, a paired device can still ask', async () => {
    const before = pid()
    throwAway()
    await sleep(15_000)
    assert.equal(pid(), before, 'the app ended')
    assert(service(), 'no foreground service')
    shell('cmd', 'statusbar', 'expand-notifications')
    await sleep(1500)
    shot('phone-reach-notification')
    shell('cmd', 'statusbar', 'collapse')
    const count = arrived().length
    await offer(small)
    assert.equal(pid(), before, 'it is another process')
    await until('the file', () => arrived().length > count)
    // The window that came is as good as the first one.
    await home()
    await press('Settings')
    await title('Settings')
    // And once more, because the second window is made in another way.
    throwAway()
    await sleep(3000)
    await offer(small)
    await home()
  })

  await part('pictures come without a question after a yes to that, and the phone says so', async () => {
    const unasked = async () => (await page.invoke('devices'))[0].unasked_files
    const settings = async () => {
      await home()
      await press('Devices')
      await press(device!.name)
      await title('Device')
    }
    const photo = join(work, 'beach.png')
    const sunset = join(work, 'sunset.png')
    const bill = join(work, 'bill.pdf')
    for (const it of [photo, sunset, bill]) writeFileSync(it, randomBytes(50_000))
    assert.equal(await unasked(), false)
    await settings()
    await press('Pictures and the like')
    await until('the question', () => screen().includes('without asking?'))
    shot('phone-unasked-question')
    await answer('Do not ask')
    await until('the switch', unasked)
    shot('phone-unasked')
    throwAway()
    await sleep(3000)
    const send = async (file: string) => {
      const sender = command('pc', 'send', file, '--to', device!.phone)
      await until('the end of the command', () => sender.ended !== undefined, 120_000).catch((error) => { throw new Error(`${error.message}. It said: ${sender.said}`) })
      assert.equal(sender.ended, 0, sender.said)
      await until('the picture', () => shell('ls', '/sdcard/Download/Punch').includes(basename(file)))
    }
    await send(photo)
    await notice('beach.png arrived')
    // A second one does not hide the first.
    await send(sunset)
    await notice('2 files arrived')
    assert(isAway(), 'the app came to the front by itself')
    shell('cmd', 'statusbar', 'expand-notifications')
    await sleep(1500)
    shot('phone-unasked-notification')
    await tap('2 files arrived')
    await until('no notification of it', () => !notices().some((it) => it.includes('files arrived')))
    await open()
    page = await attach()
    throwAway()
    await sleep(3000)
    // Anything else still asks.
    await offer(bill)
    await settings()
    await press('Pictures and the like')
    await until('the switch', async () => !(await unasked()))
    throwAway()
    await sleep(3000)
    await offer(photo)
    await home()
  })

  await part('the notification turns it off', async () => {
    throwAway()
    await notice('Punch stays reachable')
    await sleep(2000)
    shell('cmd', 'statusbar', 'expand-notifications')
    await tap('Turn off')
    shell('cmd', 'statusbar', 'collapse')
    await until('no service', () => !service())
    await until('no notification', () => notices().length === 0)
    const late = command('pc', 'send', small, '--to', device!.phone)
    await until('the end of the command', () => late.ended !== undefined, 120_000)
    assert.notEqual(late.ended, 0, late.said)
    assert.equal(notices().length, 0)
    await open()
    page = await attach()
    assert.equal(await reach(), false)
  })

  const TILE = `${PACKAGE}/.ReachTile`
  await part('the tile turns it on and off', async () => {
    shell('cmd', 'statusbar', 'add-tile', TILE)
    key('KEYCODE_HOME')
    await until('the launcher', isAway)
    await sleep(3000)
    shell('cmd', 'statusbar', 'expand-settings')
    await sleep(3000)
    shot('phone-tile-off')
    shell('cmd', 'statusbar', 'click-tile', TILE)
    await until('the service', service)
    step(`  after the tile, the app is ${isAway() ? 'still away' : 'open'}`)
    shell('cmd', 'statusbar', 'expand-settings')
    await sleep(3000)
    shot('phone-tile-on')
    shell('cmd', 'statusbar', 'click-tile', TILE)
    await until('no service', () => !service())
    shell('cmd', 'statusbar', 'collapse')
    await open()
    page = await attach()
    assert.equal(await reach(), false)
  })

  await part('the tile asks before the first time', async () => {
    page.close()
    shell('am', 'force-stop', PACKAGE)
    // As if nobody ever agreed.
    shell('run-as', PACKAGE, 'rm', '-f', 'shared_prefs/reach.xml')
    // Android ignores a tap on a tile that nobody sees.
    shell('cmd', 'statusbar', 'expand-settings')
    await sleep(4000)
    shell('cmd', 'statusbar', 'click-tile', TILE)
    await until('the question', () => screen().includes('while Punch is closed'))
    assert.equal(service(), false)
    await answer('Stay reachable')
    await until('the service', service)
    await open()
    page = await attach()
    assert.equal(await reach(), true)
  })

  await part('after a restart of the phone, it is reachable again', async () => {
    if (!(await reach())) {
      void page.invoke('set_reach', { on: true }).catch(() => {})
      await answer('Stay reachable')
      await until('the service', service)
    }
    page.close()
    // A restart empties it.
    shell('logcat', '-d', '-f', '/sdcard/Download/before.txt')
    adb('reboot')
    await sleep(10_000)
    adb('wait-for-device')
    await until('Android', () => shell('getprop', 'sys.boot_completed').trim() === '1', 300_000)
    adb('reverse', 'tcp:18470', 'tcp:18470')
    await until('the service', service, 180_000)
    await until('the notification', () => notices().some((it) => it.includes('Paired devices can reach this phone')), 180_000)
    assert(isAway(), 'the app opened by itself')
    shell('input', 'keyevent', 'KEYCODE_WAKEUP')
    shell('wm', 'dismiss-keyguard')
    const count = arrived().length
    await offer(small)
    await until('the file', () => arrived().length > count)
    await home()
  })

  // Late, because its notifications stay, and would hide the one of Punch.
  const MIRROR = `${PACKAGE}/.Mirror`
  await part('notifications go to a computer after a yes on both sides, also without a window', async () => {
    const { name } = await page.invoke('this_device')
    const allowing = command('pc', 'devices', 'allow', name, 'notifications')
    await until('the end of the command', () => allowing.ended === 0)
    const listening = command('pc', 'listen', '--dest', work)
    await says(listening, 'Ready.')
    // `Lunch at one` is the text, and comes from an app with the name "Shell".
    const post = (tag: string, text: string) => shell(`cmd notification post -t Anna ${tag} '${text}'`)
    shell('cmd', 'notification', 'allow_listener', MIRROR)
    post('early', 'nobody chose that')
    await sleep(5000)
    await home()
    await press('Devices')
    await press(device!.name)
    await title('Device')
    await press('Show my notifications')
    await until('the question', () => screen().includes('Show the notifications of this phone on'))
    shot('phone-notices-question')
    await answer('Show them there')
    await until('the switch', async () => (await page.invoke('devices'))[0].notified)
    assert.equal(await page.invoke('may_read_notifications'), true)
    shot('phone-notices')
    // Android connects it in its own time.
    await until('the first one', async () => {
      post('first', `Lunch at one ${Math.random()}`)
      await sleep(5000)
      return listening.said.includes('Anna | Lunch at one')
    }, 90_000)
    assert(!listening.said.includes('nobody chose that'))
    throwAway()
    await sleep(15_000)
    post('second', 'without a window')
    await says(listening, 'Anna | without a window', 60_000)
    assert(!adb('logcat', '-d').includes('without a window'), 'the text is in the log')
    await open()
    page = await attach()
    await page.invoke('deny_notifications', { device: device!.id })
    post('third', 'too late')
    await sleep(8000)
    assert(!listening.said.includes('too late'), 'it still sends them')
    listening.child.kill()
    shell('cmd', 'notification', 'disallow_listener', MIRROR)
    await home()
  })

  await part('a device that was removed cannot come back', async () => {
    await press('Devices')
    await press(device!.name)
    await title('Device')
    await press('Remove device')
    await answer('Remove device')
    await until('the end of the device', async () => (await page.invoke('devices')).length === 0)
    const gone = command('pc', 'send', small, '--to', device!.phone)
    await until('the end of the command', () => gone.ended !== undefined, 120_000)
    assert.notEqual(gone.ended, 0, gone.said)
    assert(!(await session((it) => it.state.is === 'question')), 'there was a question')
    assert.equal(await page.invoke('set_reach', { on: false }), false)
    await until('no service', () => !service())
    page.close()
  })

  assert.deepEqual(failed, [], 'some of it does not work')
}
