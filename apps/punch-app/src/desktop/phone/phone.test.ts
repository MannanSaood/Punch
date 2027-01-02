import assert from 'node:assert/strict'
import { test } from 'node:test'
import type { PhoneInput } from '../../shared/types.ts'
import { codecOf } from './film.ts'
import { keyOf, spot, typed, Wheel } from './finger.ts'
import { Line } from './sound.ts'

const box = { left: 10, top: 20, width: 100, height: 200 }

test('the codec is in the first picture', () => {
  assert.equal(codecOf(new Uint8Array([0, 0, 0, 1, 0x67, 0x42, 0xc0, 0x1f, 1, 2])), 'avc1.42c01f')
  assert.equal(codecOf(new Uint8Array([0, 0, 0, 1, 0x65, 1, 2, 3])), undefined)
})

test('sound is even, and never late for long', () => {
  const line = new Line()
  const near = (it: number | undefined, wanted: number) => assert(it !== undefined && Math.abs(it - wanted) < 1e-9, `${it} is not ${wanted}`)
  near(line.at(1, 0.02), 1.08)
  near(line.at(1.05, 0.02), 1.1)
  // After a pause, it starts anew.
  near(line.at(5, 0.02), 5.08)
  // A second of it comes at once: what is too much is left out.
  const all = Array.from({ length: 50 }, () => line.at(5, 0.02)).filter((it) => it !== undefined)
  assert(all.at(-1)! < 5.32 && all.length === 11, `${all}`)
  assert.equal(line.at(5.1, 0.02), undefined)
  near(line.at(5.25, 0.02), 5.32)
})

test('a finger stays on the screen', () => {
  assert.deepEqual(spot(box, 10, 20), { x: 0, y: 0 })
  assert.deepEqual(spot(box, 60, 500), { x: 32768, y: 65535 })
})

test('the wheel is one finger that is lifted in the end', () => {
  const sent: PhoneInput[] = []
  const wheel = new Wheel((it) => sent.push(it))
  for (let it = 0; it < 7; it += 1) wheel.turn(box, 60, 120, { x: 0, y: 40 })
  wheel.stop(box)
  wheel.stop(box)
  const phases = sent.map((it) => (it.do === 'touch' ? it.phase : ''))
  for (const [index, it] of phases.entries()) assert(it !== 'move' || phases[index - 1] !== 'up')
  assert.equal(phases.filter((it) => it === 'down').length, phases.filter((it) => it === 'up').length)
  assert.equal(phases.at(-1), 'up')
})

test('text has no keys in it', () => {
  assert.deepEqual(typed('a\tb\r\n\u001bc'), [{ do: 'type', text: 'a b' }, { do: 'key', key: 'enter' }, { do: 'type', text: 'c' }])
  const long = typed('👋'.repeat(450))
  assert.equal(long.length, 3)
  for (const it of long) assert(it.do === 'type' && new TextEncoder().encode(it.text).length <= 1000)
  assert.equal(keyOf('constructor'), undefined)
})
