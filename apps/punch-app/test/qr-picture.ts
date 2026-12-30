// Writes a picture of a QR code, for the camera of an emulator to look at.
//   node test/qr-picture.ts <file.png> <text>
import { writeFileSync } from 'node:fs'
import { crc32, deflateSync } from 'node:zlib'
import { encode } from 'uqr'

/** Dark on light in the middle of a picture. It is upright like the phone: the
 * emulator cuts off the right side of a wide one. */
export function picture(file: string, text: string, wide = 720, high = 960) {
  const { size, data } = encode(text, { ecc: 'M', border: 4 })
  const scale = Math.floor((wide * 0.75) / size)
  const [left, top] = [(wide - size * scale) >> 1, (high - size * scale) >> 1]
  // Each line starts with a byte that says how it is stored: 0 is "as it is".
  const lines = Buffer.alloc((wide * 3 + 1) * high, 235)
  for (let y = 0; y < high; y += 1) {
    const start = y * (wide * 3 + 1)
    lines[start] = 0
    const row = data[Math.floor((y - top) / scale)]
    for (let x = 0; row && x < wide; x += 1)
      if (row[Math.floor((x - left) / scale)]) lines.fill(15, start + 1 + x * 3, start + 4 + x * 3)
  }
  const part = (name: string, body: Buffer) => {
    const all = Buffer.concat([Buffer.from(name), body])
    const [length, check] = [Buffer.alloc(4), Buffer.alloc(4)]
    length.writeUInt32BE(body.length)
    check.writeUInt32BE(crc32(all))
    return Buffer.concat([length, all, check])
  }
  const head = Buffer.alloc(13)
  head.writeUInt32BE(wide, 0)
  head.writeUInt32BE(high, 4)
  // Eight bits each for red, green and blue.
  head.set([8, 2, 0, 0, 0], 8)
  const start = Buffer.from([137, 80, 78, 71, 13, 10, 26, 10])
  writeFileSync(file, Buffer.concat([start, part('IHDR', head), part('IDAT', deflateSync(lines)), part('IEND', Buffer.alloc(0))]))
}

if (process.argv[1]?.endsWith('qr-picture.ts')) picture(process.argv[2]!, process.argv[3]!)
