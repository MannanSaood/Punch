import assert from 'node:assert/strict'
import { test } from 'node:test'
import { changed, combined, isReply, KEYS, tapped } from './keys.ts'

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
