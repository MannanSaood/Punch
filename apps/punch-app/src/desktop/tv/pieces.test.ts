import assert from 'node:assert/strict'
import { test } from 'node:test'
import { Clock, fit, pack } from './pieces.ts'

test('pieces as Rust reads them', () => {
  const all = pack([
    { sound: false, key: true, time: 123_456, data: Uint8Array.of(7, 8, 9) },
    { sound: true, key: false, time: -1, data: new Uint8Array() },
  ])
  // The same numbers as in `desktop/tv.rs`.
  const picture = [3, 0, 0, 0, 2, 64, 226, 1, 0, 0, 0, 0, 0, 7, 8, 9]
  assert.deepEqual([...all], [...picture, 0, 0, 0, 0, 1, 255, 255, 255, 255, 255, 255, 255, 255])
})

test('a screen keeps its form', () => {
  const most = { width: 1280, height: 720 }
  assert.deepEqual(fit(1920, 1080, most), most)
  assert.deepEqual(fit(1080, 1920, most), { width: 406, height: 720 })
  assert.deepEqual(fit(801, 601, most), { width: 802, height: 602 })
  assert.deepEqual(fit(1, 1, most), { width: 2, height: 2 })
})

test('times stay even until they are far off', () => {
  const clock = new Clock()
  assert.equal(clock.at(1000, 50_000), 50_000)
  assert.equal(clock.at(34_333, 90_000), 83_333)
  // The sound was off for a while.
  assert.equal(clock.at(67_666, 900_000), 900_000)
  assert.equal(clock.at(101_000, 930_000), 933_334)
})
