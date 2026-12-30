import { encode } from 'uqr'

/** What a QR code says: the code and nothing else, so that it only saves typing.
 * Rust reads it with `PairingCode::from_qr` and refuses everything that is not
 * exactly this. */
export const qrText = (code: string) => `PUNCH:${code}`

/** The empty edge that every scanner needs, in modules. */
export const EDGE = 4

/** A QR code as the path of an SVG with one unit for each module. */
export function qrPath(code: string) {
  // M repairs 15%: enough for a screen, and the modules stay large.
  const { size, data } = encode(qrText(code), { ecc: 'M', border: 0 })
  let path = ''
  data.forEach((row, y) => {
    for (let x = 0; x < size; x += 1) {
      if (!row[x]) continue
      const from = x
      while (row[x + 1]) x += 1
      path += `M${from + EDGE} ${y + EDGE}h${x - from + 1}v1H${from + EDGE}z`
    }
  })
  return { path, size: size + 2 * EDGE }
}
