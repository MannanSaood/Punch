import assert from 'node:assert/strict'
import { test } from 'node:test'
import type { PhoneInput } from '../../shared/types.ts'
import { codecOf } from './film.ts'
import { keyOf, spot, typed, Wheel } from './finger.ts'

const box = { left: 10, top: 20, width: 100, height: 200 }

test('the codec is in the first picture', () => {
  assert.equal(codecOf(new Uint8Array([0, 0, 0, 1, 0x67, 0x42, 0xc0, 0x1f, 1, 2])), 'avc1.42c01f')
  assert.equal(codecOf(new Uint8Array([0, 0, 0, 1, 0x65, 1, 2, 3])), undefined)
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
