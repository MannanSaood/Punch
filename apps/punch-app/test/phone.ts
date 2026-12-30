// What only a phone does: the screens, tapped like a person does, and what goes
// on when nobody looks. `drive.ts` calls this with an emulator.
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { randomBytes } from 'node:crypto'
import { mkdirSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'

type Page = { run(it: string): Promise<any>; invoke(command: string, args?: object): Promise<any>; close(): void; early(source: string): void }
type Command = { child: { stdin: { write(it: string): void } | null; kill(): void }; said: string; ended: number | null | undefined }
type Tools = {
  PACKAGE: string
  work: string
  adb: (...rest: string[]) => string
  until: <T>(what: string, look: () => T | Promise<T>, time?: number) => Promise<NonNullable<T>>
  step: (text: string) => void
  shot: (name: string) => void
  tap: (text: string) => Promise<void>
  answer: (yes: string) => Promise<void>
  command: (home: string, ...rest: string[]) => Command
  open: (byIcon?: boolean) => Promise<void>
  attach: () => Promise<Page>
  /** How many pages there are. */
  pages: () => Promise<number>
}
const sleep = (time: number) => new Promise((done) => setTimeout(done, time))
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

export async function phone(tools: Tools, camera: boolean) {
  const { PACKAGE, work, adb, until, step, shot, tap, answer, command, open, attach, pages } = tools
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
  const isAway = () => !shell('dumpsys', 'window').match(/mCurrentFocus=.*/)?.[0].includes(PACKAGE)
  const home = async () => {
    await page.run(`history.state.depth && history.go(-history.state.depth)`)
    await title('Punch')
  }

  let other: Command | undefined
  let host: Command | undefined
  let device: { name: string } | undefined
  /** One that fails does not hide what the others would find. */
  const failed: string[] = []
  const part = async (name: string, test: () => Promise<void>) => {
    step(`phone: ${name}`)
    try {
      await test()
    } catch (error) {
      failed.push(name)
      console.error(error)
      try {
        console.error(`on the phone: ${[...screen().matchAll(/(?:text|content-desc)="([^"]+)"/g)].map((it) => it[1]).join(' | ')}`)
      } catch {
        // The tool that reads the screen fails now and then.
      }
      shot(`failed-${failed.length}`)
      shell('cmd', 'statusbar', 'collapse')
      shell('settings', 'put', 'system', 'font_scale', '1.0')
      page.close()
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
    writeFileSync(join(work, 'risk', 'setup.exe'), randomBytes(5000))
    const risky = command('one', 'send', join(work, 'risk', 'setup.exe'))
    await press('Receive')
    await title('Receive')
    await typeCode(await code(risky))
    await press('Continue')
    await title('Punch asks you')
    await until('the dialog', () => screen().includes('setup.exe'))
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
      return it?.permissions.includes('files') && it
    })
    shot('phone-device')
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
    await terminal(listening)
    const shown = (text: string, times = 1) => until(`the terminal to show ${text}`, () => page.run(`document.querySelector('.xterm-rows')?.innerText.split(${JSON.stringify(text)}).length > ${times}`))
    await page.run(`document.querySelector('.xterm-helper-textarea').focus()`)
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
    page.close()
    page = await attach()
    await title('Terminal')
  })

  await part('a terminal right after a new start stays open', async () => {
    const listening = (host ??= command('pc', 'listen', '--dest', work))
    for (let left = 4; left > 0; left -= 1) {
      page.close()
      shell('am', 'force-stop', PACKAGE)
      await sleep(1000)
      await open()
      const watching = await attach()
      page = await attach()
      // To the log of Android, in case the page goes away by itself.
      watching.early(`(() => {
        const tell = (it) => console.warn('watch ' + location.pathname + ' ' + Math.round(performance.now()) + ': ' + it)
        tell('starts, entries: ' + history.length)
        navigation.addEventListener('navigate', (it) => tell(['navigate', it.navigationType, it.destination.url, it.destination.index, it.userInitiated].join(' ')))
        for (const name of ['popstate', 'pagehide', 'click', 'focusin'])
          addEventListener(name, (it) => tell([name, it.target?.tagName, it.isTrusted].join(' ')), true)
        for (const name of ['back', 'go'])
          Object.defineProperty(history, name, { value: (...rest) => { tell(name + new Error().stack); History.prototype[name].apply(history, rest) } })
      })()`)
      await terminal(listening)
      if (left % 2) await sleep(3000)
      shell('input', 'text', 'echo%sagain')
      await sleep(2000)
      assert.equal(await page.run('location.pathname'), '/terminal.html', `it went away: ${listening.said}`)
      await press('Stop')
      await says(listening, 'The terminal is closed')
      watching.close()
    }
    page.close()
    page = await attach()
    await title('Terminal')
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
    const task = shell('am', 'stack', 'list').match(new RegExp(`taskId=(\\d+): ${PACKAGE}`))?.[1]
    assert(task, 'no task')
    page.close()
    shell('am', 'stack', 'remove', task)
    await until('the end of the app', () => {
      try {
        return !shell('pidof', PACKAGE).trim()
      } catch {
        return true
      }
    })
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

  assert.deepEqual(failed, [], 'some of it does not work')
}
