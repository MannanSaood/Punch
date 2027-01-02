// The app on a TV, with nothing but the keys of a remote control. `drive.ts`
// calls this with an emulator of a TV.
import assert from 'node:assert/strict'

type Page = { run(it: string): Promise<any>; invoke(command: string, args?: object): Promise<any>; close(): void }
type Command = { child: { stdin: { write(it: string): void } | null }; said: string; ended: number | null | undefined }
type Tools = {
  PACKAGE: string
  server: string
  adb: (...rest: string[]) => string
  until: <T>(what: string, look: () => T | Promise<T>, time?: number) => Promise<Exclude<NonNullable<T>, false>>
  step: (text: string) => void
  shot: (name: string) => void
  nodes: () => string[]
  command: (home: string, ...rest: string[]) => Command
  farTv: (home: string) => Command
  /** Something in Android that goes on. */
  serve: (...rest: string[]) => void
  open: (byIcon?: boolean) => Promise<void>
  attach: () => Promise<Page>
}
const sleep = (time: number) => new Promise((done) => setTimeout(done, time))

export async function television(tools: Tools) {
  const { PACKAGE, server, adb, until, step, shot, nodes, command, farTv, serve, open, attach } = tools
  const shell = (...rest: string[]) => adb('shell', ...rest)
  const key = (name: string) => shell('input', 'keyevent', `KEYCODE_${name}`)

  step('the app is on the start page of a TV')
  const start = shell('cmd', 'package', 'query-activities', '--brief', '-a', 'android.intent.action.MAIN', '-c', 'android.intent.category.LEANBACK_LAUNCHER')
  assert(start.includes(PACKAGE), start)

  await open()
  let page = await attach()
  const title = (text: string) =>
    until(`the title ${text}`, () => page.run(`document.querySelector('main h1')?.innerText === ${JSON.stringify(text)}`)).catch(async (error) => {
      const heard = await page.run('window.heard ?? []').catch(() => 'nothing any more')
      throw new Error(`${error.message}, and the page heard ${JSON.stringify(heard)}`)
    })
  /** An app that just started may miss a key. A person presses again, but not
   * for long. "Up" changes nothing at the top of the page. */
  const hears = async () => {
    await page.run(`(() => {
      window.heard = []
      for (const name of ['keydown', 'click', 'popstate'])
        addEventListener(name, (it) => window.heard.push([name, it.key ?? '', document.activeElement?.innerText ?? ''].join(' ')), true)
    })()`)
    const start = Date.now()
    for (let missed = 0; ; missed += 1) {
      key('DPAD_UP')
      await sleep(300)
      if (await page.run('window.heard.length')) return console.log(`  keys that were missed: ${missed}, heard after ${Date.now() - start} ms`)
      assert(Date.now() - start < 10_000, 'the page does not hear the remote control')
    }
  }
  /** Goes to a button in the page with the arrows, and presses it. */
  const press = async (text: string) => {
    for (const way of ['DPAD_DOWN', 'DPAD_UP'])
      for (let i = 0; i < 8; i += 1) {
        const on = await page.run('document.activeElement?.innerText ?? ""')
        if (on.startsWith(text)) return key('DPAD_CENTER')
        key(way)
        await sleep(200)
      }
    throw new Error(`the remote control does not get to ${text}`)
  }
  /** The same for a question, which is no page. */
  const answer = async (text: string) => {
    await until(`the question with ${text}`, () => {
      if (nodes().some((it) => it.includes(`text="${text}"`))) return true
      // Android does not list what is below the edge.
      key('DPAD_DOWN')
      return false
    })
    let last = ''
    for (let i = 0; i < 16; i += 1) {
      const on = nodes().find((it) => it.includes('focused="true"')) ?? ''
      if (on.includes(`text="${text}"`)) {
        shot(`tv-question-${text.toLowerCase().replaceAll(' ', '-')}`)
        return key('DPAD_CENTER')
      }
      // The two answers can be next to each other. What is long scrolls first.
      key(on && on === last ? 'DPAD_RIGHT' : 'DPAD_DOWN')
      last = on
      await sleep(300)
    }
    throw new Error(`the remote control does not get to ${text}`)
  }

  const here = await page.invoke('this_device')
  assert.equal(here.television, true)
  assert.notEqual(here.name, 'My device')
  await title(here.name)
  await hears()
  shot('tv-first')

  const changing = page.invoke('change_settings', { change: { server } })
  await answer('Change')
  assert.equal(await changing, true)

  step('pairs with a computer')
  await press('Pair a device')
  const code = await until('the code', () => page.run(`document.querySelector('.code')?.innerText`))
  shot('tv-code')
  const pairing = command('one', 'pair', code)
  await until('the words', () => pairing.said.includes('(yes/no):'))
  // An answer that comes faster than anybody can read does not count.
  await sleep(1300)
  pairing.child.stdin!.write('yes\n')
  await answer('They match')
  await answer('Allow')
  await answer('Stay reachable')
  const [device] = await until('the permission', async () => {
    const all = await page.invoke('devices')
    return all[0]?.permissions.length && all
  })
  assert.deepEqual(device.permissions, ['tv'])
  await until('the service', async () => (await page.invoke('reach')).on)
  await title(here.name)
  shot('tv-paired')

  step('"Back" goes back, and then leaves the app')
  await press(device.name)
  await title(device.name)
  shot('tv-device')
  key('BACK')
  await title(here.name)
  key('BACK')
  await until('another app', () => !shell('dumpsys', 'window').match(/mCurrentFocus=.*/)?.[0].includes(PACKAGE))
  page.close()

  // Stands in for the receiver that a real TV has.
  const receiver = () => {
    const ip = shell('ip', '-4', '-o', 'addr').match(/inet ((?:10|192\.168|172)\.[\d.]+)/)?.[1]
    assert(ip, 'the emulator has no network')
    serve('toybox', 'nc', '-L', '-s', ip, '-p', '8009', 'cat')
  }
  const isFound = async () => {
    const looking = farTv('one')
    await until('the end of looking', () => looking.ended !== undefined, 120_000)
    console.log(looking.said.replace(/^/gm, '  | '))
    return looking.said.includes(`found ${JSON.stringify(here.name)}`) && looking.said.includes('connected: true')
  }

  step('is found from elsewhere, while the app is not open')
  receiver()
  await until('the TV', isFound, 180_000)

  step('is found after a restart, without anybody who opens the app')
  adb('reboot')
  await sleep(10_000)
  adb('wait-for-device')
  await until('Android', () => shell('getprop', 'sys.boot_completed').trim() === '1', 300_000)
  adb('reverse', `tcp:${new URL(server).port}`, `tcp:${new URL(server).port}`)
  await until('the network', () => (receiver(), true))
  await until('the TV', isFound, 300_000)

  step('and not any more, when it may not do that')
  await open()
  page = await attach()
  await title(here.name)
  await hears()
  await press(device.name)
  await title(device.name)
  await press('Do not let it')
  await until('the end of it', async () => !(await page.invoke('devices'))[0].permissions.length)
  assert(!(await isFound()))
  page.close()
  console.log('All of it works on a TV.')
}
