import assert from 'node:assert/strict'
import { test } from 'node:test'
import { changed, combined, isReply, KEYS, tapped } from './keys.ts'
import { gate } from '../shared/alive/feel.ts'
import type { Feel } from '../shared/types.ts'
import { feels, Hands, Touch, typed } from './touch.ts'

const none = { ctrl: false, alt: false }
const ctrl = { ctrl: true, alt: false }
const alt = { ctrl: false, alt: true }
const key = (name: string) => KEYS.find((it) => it.name === name)!

test('Ctrl and Alt change one character, and never pasted text', () => {
  assert.equal(combined('c', ctrl), '\x03')
  assert.equal(combined('C', ctrl), '\x03')
  assert.equal(combined('[', ctrl), '\x1b')
  assert.equal(combined(' ', ctrl), '\0')
  assert.equal(combined('-', ctrl), '\x1f')
  assert.equal(combined('é', ctrl), 'é')
  assert.equal(combined('cd', ctrl), 'cd')
  assert.equal(combined('b', alt), '\x1bb')
  assert.equal(combined('rm -rf', alt), 'rm -rf')
  assert.equal(combined('x', none), 'x')
})

test('arrows follow the mode of the program and the held keys', () => {
  assert.equal(tapped(key('up'), false, none), '\x1b[A')
  assert.equal(tapped(key('up'), true, none), '\x1bOA')
  assert.equal(tapped(key('left'), true, ctrl), '\x1b[1;5D')
  assert.equal(tapped(key('HOME'), false, alt), '\x1b[1;3H')
  assert.equal(tapped(key('PGUP'), true, none), '\x1b[5~')
  assert.equal(tapped(key('TAB'), false, none), '\t')
  assert.equal(tapped(key('CTRL'), false, none), '')
})

test('answers of the terminal are not typed', () => {
  for (const it of ['\x1b[?1;2c', '\x1b[>0;276;0c', '\x1b[12;40R', '\x1b[0n', '\x1b[I', '\x1b[O', '\x1b[?2004;1$y']) assert(isReply(it), it)
  for (const it of ['c', '\x1b', '\x1b[A', '\x1b[1;5D', '\x1b[5~', '\x1bOA', '\x1b[200~c\x1b[201~']) assert(!isReply(it), it)
})

test('a keyboard on the screen sends each change at once', () => {
  assert.equal(changed('', 'l'), 'l')
  assert.equal(changed('l', 'ls'), 's')
  assert.equal(changed('ls', 'l'), '\x7f')
  assert.equal(changed('teh', 'the '), '\x7f\x7fhe ')
  assert.equal(changed('a', 'a\n'), '\r')
  assert.equal(changed('a\u{1f600}', 'a'), '\x7f')
  assert.equal(changed('same', 'same'), '')
})

const click = (button: string) => [{ do: 'press', button }, { do: 'release', button }]

test('a tap clicks, and how many fingers it has says which button', () => {
  const touch = new Touch()
  for (const [count, button] of [[1, 'left'], [2, 'right'], [3, 'middle']] as const) {
    const at = count * 10_000
    for (let id = 0; id < count; id++) assert.deepEqual(touch.down(id, id * 50, 0, at), [])
    for (let id = 1; id < count; id++) assert.deepEqual(touch.up(id, at + 80), [])
    assert.deepEqual(touch.up(0, at + 90), click(button))
  }
  // Too long, too far, and too many.
  touch.down(0, 0, 0, 50_000)
  assert.deepEqual(touch.up(0, 50_400), [])
  touch.down(0, 0, 0, 60_000)
  assert(touch.move(0, 20, 0, 60_050).length)
  assert.deepEqual(touch.up(0, 60_100), [])
  for (let id = 0; id < 4; id++) touch.down(id, 0, 0, 70_000)
  for (let id = 0; id < 4; id++) assert.deepEqual(touch.up(id, 70_010), [])
})

test('one finger moves, and nothing that is slow gets lost', () => {
  const touch = new Touch()
  touch.down(0, 0, 0, 0)
  assert.deepEqual(touch.move(0, 3, 0, 20), [], 'it only trembles')
  let sum = 0
  for (let x = 4; x <= 103; x++)
    for (const it of touch.move(0, x, 0, x * 1000)) {
      assert(it.do === 'move' && Number.isInteger(it.x) && Object.is(it.y, 0))
      sum += it.x
    }
  assert(sum > 110 && sum < 122, String(sum))
})

test('two fingers scroll in the way that they go', () => {
  const touch = new Touch()
  touch.down(0, 0, 0, 0)
  touch.down(1, 50, 0, 5)
  let sum = 0
  for (let y = 10; y <= 180; y += 10) for (const id of [0, 1]) for (const it of touch.move(id, id * 50, y, y * 5)) if (it.do === 'scroll') sum += it.y
  assert(sum <= -8 && sum >= -10, String(sum))
  // The one that stays must not make the pointer jump.
  assert.deepEqual(touch.up(1, 1000), [])
  assert.deepEqual(touch.move(0, 90, 90, 1010), [])
  assert.deepEqual(touch.up(0, 1020), [])
})

test('a tap and then a finger that moves drags, until it is gone', () => {
  const touch = new Touch()
  touch.down(0, 0, 0, 0)
  assert.deepEqual(touch.up(0, 50), click('left'))
  touch.down(0, 0, 0, 150)
  assert.deepEqual(touch.move(0, 20, 0, 200)[0], { do: 'press', button: 'left' })
  assert(touch.move(0, 40, 0, 220).every((it) => it.do === 'move'))
  assert.deepEqual(touch.up(0, 900), [{ do: 'release', button: 'left' }])
  // Android takes the finger away in the middle.
  touch.down(0, 0, 0, 2000)
  touch.up(0, 2050)
  touch.down(0, 0, 0, 2100)
  touch.move(0, 20, 0, 2150)
  assert.deepEqual(touch.stop(), [{ do: 'release', button: 'left' }])
  assert.deepEqual(touch.stop(), [])
})

test('what waits for the network is put together, and keeps its order', async () => {
  const sent: object[] = []
  const go: (() => void)[] = []
  const hands = new Hands((it) => (sent.push(it), new Promise<void>((done) => go.push(done))))
  hands.do({ do: 'move', x: 1, y: 1 })
  for (let i = 0; i < 9; i++) hands.do({ do: 'move', x: 2, y: -1 })
  hands.do({ do: 'press', button: 'left' }, { do: 'move', x: 5, y: 0 }, { do: 'release', button: 'left' })
  for (let i = 0; i < 5; i++) {
    go.shift()?.()
    await new Promise((done) => setTimeout(done))
  }
  assert.deepEqual(sent, [
    { do: 'move', x: 1, y: 1 }, { do: 'move', x: 18, y: -9 }, { do: 'press', button: 'left' }, { do: 'move', x: 5, y: 0 }, { do: 'release', button: 'left' },
  ])
})

test('what is typed becomes keys and text', () => {
  assert.deepEqual(typed('\x7f\x7fhe \r'), [
    { do: 'key', key: 'backspace' }, { do: 'key', key: 'backspace' }, { do: 'type', text: 'he ' }, { do: 'key', key: 'enter' },
  ])
  // Rust refuses more than 1000 bytes at once, and nothing may be cut in two.
  const long = typed('\u{1f600}'.repeat(450))
  assert.deepEqual(long.map((it) => (it.do === 'type' ? [...it.text].length : 0)), [200, 200, 50])
  assert.deepEqual(typed(''), [])
})

test('a finger feels clicks, what it holds, and each line', () => {
  const touch = new Touch()
  touch.down(1, 0, 0, 0)
  assert.equal(feels(touch.up(1, 50)), 'press')
  touch.down(1, 0, 0, 150)
  assert.equal(feels(touch.move(1, 30, 0, 200)), 'hold')
  assert.equal(feels(touch.move(1, 60, 0, 220)), undefined)
  assert.equal(feels(touch.up(1, 400)), 'release')
  touch.down(1, 0, 0, 2000)
  touch.down(2, 50, 0, 2000)
  touch.move(1, 0, 30, 2020)
  assert.equal(feels(touch.move(2, 50, 30, 2040)), 'tick')
})

test('small steps never become one long buzz, and a click is never lost', async () => {
  let now = 0
  let done = () => {}
  const felt: Feel[] = []
  const feel = gate((_, what) => {
    felt.push(what)
    return new Promise<void>((ready) => (done = ready))
  }, () => now)
  const answered = async () => {
    done()
    await new Promise((ready) => setTimeout(ready))
  }
  feel('scrolling', 'tick')
  now = 100
  feel('scrolling', 'tick')
  assert.deepEqual(felt, ['tick'], 'the phone is not done with the first one')
  feel('touchpad', 'press')
  await answered()
  now = 110
  feel('scrolling', 'tick')
  assert.deepEqual(felt, ['tick', 'press'], 'too soon')
  now = 150
  feel('scrolling', 'tick')
  assert.deepEqual(felt, ['tick', 'press', 'tick'])
})
