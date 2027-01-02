// What a phone plays. 20 ms of Opus each time, and it should be heard together
// with the pictures, so it never waits for long.

/** Waiting so long hides that the pieces do not arrive evenly. */
const AHEAD = 0.08
/** What would wait longer is left out. */
const MOST = 0.3

/** When each piece is played, in seconds. */
export class Line {
  #next = 0
  #skips = false

  /** Nothing if the piece is to be left out. */
  at(now: number, length: number): number | undefined {
    if (this.#next < now) this.#next = now + AHEAD
    // Once for a while, and not a bit again and again.
    this.#skips = this.#next > now + (this.#skips ? AHEAD : MOST)
    if (this.#skips) return undefined
    const at = this.#next
    this.#next += length
    return at
  }
}

export class Sound {
  #context = new AudioContext({ latencyHint: 'interactive', sampleRate: 48_000 })
  #line = new Line()
  #decoder?: AudioDecoder
  #count = 0

  add(data: Uint8Array<ArrayBuffer>) {
    // Some web views want a click first.
    if (this.#context.state === 'suspended') void this.#context.resume().catch(() => {})
    try {
      if (this.#decoder?.state !== 'configured') {
        this.#decoder = new AudioDecoder({ output: (it) => this.#play(it), error: () => {} })
        this.#decoder.configure({ codec: 'opus', sampleRate: 48_000, numberOfChannels: 2 })
      }
      this.#decoder.decode(new EncodedAudioChunk({ type: 'key', timestamp: this.#count++ * 20_000, data }))
    } catch {
      // The phone can still be seen, and the next piece may be fine.
    }
  }

  #play(data: AudioData) {
    try {
      if (this.#context.state !== 'running') return
      const at = this.#line.at(this.#context.currentTime, data.numberOfFrames / data.sampleRate)
      if (at === undefined) return
      const buffer = this.#context.createBuffer(data.numberOfChannels, data.numberOfFrames, data.sampleRate)
      for (let it = 0; it < data.numberOfChannels; it += 1) data.copyTo(buffer.getChannelData(it), { planeIndex: it, format: 'f32-planar' })
      const source = new AudioBufferSourceNode(this.#context, { buffer })
      source.connect(this.#context.destination)
      source.start(at)
    } finally {
      data.close()
    }
  }

  end() {
    if (this.#decoder && this.#decoder.state !== 'closed') this.#decoder.close()
    void this.#context.close().catch(() => {})
  }
}
