// Draws the screen of a phone. Each picture comes as one message: 1 if it is a
// whole one, the size, and then H.264 with start codes.

/** What a decoder has to know, from the start of a whole picture. */
export function codecOf(data: Uint8Array): string | undefined {
  for (let it = 0; it + 6 < data.length; it += 1) {
    const starts = data[it] === 0 && data[it + 1] === 0 && data[it + 2] === 1
    if (starts && (data[it + 3]! & 31) === 7)
      return `avc1.${[...data.subarray(it + 4, it + 7)].map((it) => it.toString(16).padStart(2, '0')).join('')}`
  }
  return undefined
}

export class Film {
  #decoder?: VideoDecoder
  #codec = ''
  #count = 0
  #canvas: HTMLCanvasElement
  #shown: (width: number, height: number) => void
  #lost: () => void

  /** `lost` asks for a whole picture, and `shown` hears the size of each one. */
  constructor(canvas: HTMLCanvasElement, shown: (width: number, height: number) => void, lost: () => void) {
    this.#canvas = canvas
    this.#shown = shown
    this.#lost = lost
  }

  /** Returns once the decoder has room for the next one. */
  async add(message: ArrayBuffer) {
    const view = new DataView(message)
    const whole = view.getUint8(0) === 1
    const data = new Uint8Array(message, 5)
    if (whole) {
      const codec = codecOf(data)
      if (codec && (codec !== this.#codec || this.#decoder?.state !== 'configured')) this.#start(codec)
    }
    const decoder = this.#decoder
    if (decoder?.state !== 'configured') {
      if (!whole) this.#lost()
      return
    }
    try {
      decoder.decode(new EncodedVideoChunk({ type: whole ? 'key' : 'delta', timestamp: this.#count++ * 33_333, data }))
    } catch {
      return this.#broke(decoder)
    }
    // Not until it is drawn: some decoders keep one until the next one comes.
    while (decoder.state === 'configured' && decoder.decodeQueueSize > 2)
      await new Promise((done) => decoder.addEventListener('dequeue', done, { once: true }))
  }

  #start(codec: string) {
    this.end()
    this.#codec = codec
    const decoder: VideoDecoder = new VideoDecoder({ output: (it) => this.#draw(it), error: () => this.#broke(decoder) })
    this.#decoder = decoder
    decoder.configure({ codec, optimizeForLatency: true })
  }

  #broke(decoder: VideoDecoder) {
    if (decoder !== this.#decoder) return
    this.end()
    this.#lost()
  }

  #draw(frame: VideoFrame) {
    const { displayWidth: width, displayHeight: height } = frame
    if (this.#canvas.width !== width || this.#canvas.height !== height) Object.assign(this.#canvas, { width, height })
    this.#canvas.getContext('2d')?.drawImage(frame, 0, 0)
    frame.close()
    this.#shown(width, height)
  }

  end() {
    const decoder = this.#decoder
    this.#decoder = undefined
    if (decoder && decoder.state !== 'closed') decoder.close()
  }
}
