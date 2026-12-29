import assert from 'node:assert/strict'
import { test } from 'node:test'
import { ending, size, visible } from './format.ts'

test('hidden characters become marks', () => {
  assert.equal(visible('invoice\u202efdp.exe'), 'invoice\ufffdfdp.exe')
  for (const it of ['\u200b', '\u00ad', '\ufeff', '\u2066', '\n', '\u3164', '\u{e0041}'])
    assert.equal(visible(`a${it}b`), 'a\ufffdb')
  assert.equal(visible('Zoë 東京 .txt'), 'Zoë 東京 .txt')
})

test('the ending of a name stays apart', () => {
  assert.deepEqual(ending('photo.jpg.exe'), ['photo.jpg', '.exe'])
  assert.deepEqual(ending('.profile'), ['.profile', ''])
})

test('sizes are the same as in Rust', () => {
  assert.equal(size(999), '999 bytes')
  assert.equal(size(1000), '1.0 KB')
  assert.equal(size(999_999), '1.0 MB')
  assert.equal(size(42_000_000), '42.0 MB')
})
