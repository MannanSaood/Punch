import assert from 'node:assert/strict'
import test from 'node:test'
import type { Session } from '../shared/types.ts'
import { duration, ended, files, inside, moment, sentence, status, title, trouble } from './words.ts'

const file = (name: string) => ({ name, size: 1, risk: 'low' as const, about: '', disguised: false, fingerprint: '' })
const session = (change: Partial<Session>): Session => ({
  id: '1', kind: 'send', peer: null, state: { is: 'running' }, connection: null, files: [file('a.pdf')], progress: null,
  saved: [], port: null, streams: 0, traffic: 0, can_relay: false, group: null, guest: null, words: [], unasked: false, paused: false, touches: false, types: false, end: null, since: '2026-12-30T10:00:00Z', ended: null, ...change,
})

test('names of others cannot hide anything in a list', () => {
  const it = session({ files: [file('a\u202efdp.exe')], peer: { id: '1', name: 'Pi\u200bxel' }, state: { is: 'calling' } })
  assert.equal(title(it), 'Sending a\ufffdfdp.exe')
  assert.equal(status(it), 'Looking for Pi\ufffdxel')
  assert.equal(trouble({ code: 'busy', message: '' }, it), 'Pi\ufffdxel is busy')
  assert.equal(trouble({ code: 'other', message: '' }, { ...it, kind: 'use_port' }), 'This port is closed')
  const port = { port: 80, protocol: 'tcp' as const, name: 'We\u202eb', local_port: null }
  assert.equal(title(session({ kind: 'use_port', port })), 'Port 80, We\ufffdb')
})

test('folders are told apart from files', () => {
  const folder = { ...file('trip'), folder: { files: 312, folders: 14, risky: [], left_out: 2 } }
  assert.equal(title(session({ files: [folder] })), 'Sending trip')
  assert.equal(status(session({ files: [folder], state: { is: 'preparing' } })), 'Checking the folder')
  assert.equal(files([folder, folder]), '2 folders')
  assert.equal(files([folder, file('a')]), '2 items')
  assert.equal(inside(folder.folder), '312 files, 2 links not sent')
})

test('a code is never part of a list', () => {
  for (const is of ['code', 'lost'] as const) {
    const it = session({ state: { is, code: '7421-K7M-Q2X' } })
    assert(!`${title(it)}${status(it)}${ended(it)}`.includes('K7M'))
  }
})

test('says how something ended', () => {
  assert.equal(ended(session({ state: { is: 'done' } })), 'a.pdf was sent.')
  assert.equal(ended(session({ kind: 'receive', files: [file('a'), file('b')], state: { is: 'done' } })), '2 files were saved.')
  const failed = session({ state: { is: 'failed', error: { code: 'lost', message: 'the connection was lost' } } })
  assert.equal(ended(failed), 'Sending a.pdf: The connection was lost.')
  assert.equal(ended(session({})), '')
})

test('times are short', () => {
  assert.equal(duration(65.9), '01:05')
  assert.equal(duration(6000), '1 h 40 min')
  const now = new Date(2026, 11, 30, 0, 5)
  assert.equal(moment(new Date(2026, 11, 29, 23, 59).toISOString(), now), 'Yesterday 23:59')
  assert.equal(moment(new Date(2026, 11, 30, 0, 1).toISOString(), now), 'Today 00:01')
  assert.equal(moment(new Date(2025, 0, 2, 9, 0).toISOString(), now), '2 Jan 2025 09:00')
  assert.equal(sentence('a code starts with 4 digits'), 'A code starts with 4 digits.')
})
