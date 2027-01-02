import assert from 'node:assert/strict'
import { test } from 'node:test'
import { next } from './remote.ts'

test('arrows go through a column and stop at its ends', () => {
  assert.equal(next('ArrowDown', 0, 3), 1)
  assert.equal(next('ArrowDown', 2, 3), 2)
  assert.equal(next('ArrowUp', 2, 3), 1)
  assert.equal(next('ArrowUp', 0, 3), 0)
  assert.equal(next('ArrowUp', -1, 3), 0)
  assert.equal(next('Enter', 1, 3), undefined)
  assert.equal(next('ArrowDown', -1, 0), undefined)
})
