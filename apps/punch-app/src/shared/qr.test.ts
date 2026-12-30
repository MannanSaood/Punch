import assert from 'node:assert/strict'
import { test } from 'node:test'
import * as jsqr from 'jsqr'
import { EDGE, qrPath, qrText } from './qr.ts'

/** Draws the path the way a browser does, large enough for a camera. */
function pixels(code: string) {
  const { path, size } = qrPath(code)
  const scale = 4
  const side = size * scale
  const image = new Uint8ClampedArray(side * side * 4).fill(255)
  for (const [, x, y, wide] of path.matchAll(/M(\d+) (\d+)h(\d+)v1H\d+z/g))
    for (let row = Number(y) * scale; row < (Number(y) + 1) * scale; row += 1)
      image.fill(0, (row * side + Number(x) * scale) * 4, (row * side + (Number(x) + Number(wide)) * scale) * 4)
  for (let at = 3; at < image.length; at += 4) image[at] = 255
  return { image, side }
}

test('another program reads exactly the agreed text', () => {
  // Node and TypeScript do not agree on what this old package exports.
  const read = [jsqr.default, (jsqr.default as unknown as typeof jsqr).default].find((it) => typeof it === 'function')!
  for (const code of ['7421-K7M-Q2X', '0000-222-222', '9999-ZZZ-ZZZ']) {
    const { image, side } = pixels(code)
    assert.equal(read(image, side, side)?.data, `PUNCH:${code}`)
  }
  assert.equal(qrText('7421-K7M-Q2X'), 'PUNCH:7421-K7M-Q2X')
})

test('it stays small and has an empty edge', () => {
  const { path, size } = qrPath('7421-K7M-Q2X')
  assert.ok(size <= 25 + 2 * EDGE)
  for (const [, x, y, wide] of path.matchAll(/M(\d+) (\d+)h(\d+)/g)) {
    assert.ok(Number(x) >= EDGE && Number(y) >= EDGE)
    assert.ok(Number(x) + Number(wide) <= size - EDGE)
  }
})
