import assert from 'node:assert/strict'
import { test } from 'node:test'
import { changed, combined, KEYS, tapped } from './keys.ts'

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

test('a keyboard on the screen sends each change at once', () => {
  assert.equal(changed('', 'l'), 'l')
  assert.equal(changed('l', 'ls'), 's')
  assert.equal(changed('ls', 'l'), '\x7f')
  assert.equal(changed('teh', 'the '), '\x7f\x7fhe ')
  assert.equal(changed('a', 'a\n'), '\r')
  assert.equal(changed('a\u{1f600}', 'a'), '\x7f')
  assert.equal(changed('same', 'same'), '')
})
