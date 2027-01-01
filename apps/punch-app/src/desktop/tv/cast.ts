// Takes the screen that somebody chose, makes it small enough, and hands it to
// Rust piece by piece. Rust says how many bits it may have, and when to wait.

import { tv } from '../../shared/api.ts'
import type { TvChosen, TvNow, TvOffer } from '../../shared/types.ts'
import { Clock, fit, pack, type Piece } from './pieces.ts'

// Not in the types of TypeScript yet. Every web view of Windows has it.
declare class MediaStreamTrackProcessor<T> {
  constructor(init: { track: MediaStreamTrack })
  readable: ReadableStream<T>
}

const SIZE = { width: 1920, height: 1080 }
const FRAMES = 30
/** A screen on which nothing moves sends no pictures, and the last one may have
 * been left out. */
const AGAIN = 500
const CODECS = { h264: 'avc1.640028', vp8: 'vp8' } as const

const now = () => performance.now() * 1000

/** The web view asks what to show. Call it right after a click. */
export function choose(): Promise<MediaStream> {
  const options = {
    video: { width: { max: SIZE.width }, height: { max: SIZE.height }, frameRate: { max: FRAMES } },
    audio: { echoCancellation: false, noiseSuppression: false, autoGainControl: false },
    systemAudio: 'include',
  }
  return navigator.mediaDevices.getDisplayMedia(options as DisplayMediaStreamOptions)
}

const picture = (codec: keyof typeof CODECS, size: { width: number; height: number }, bits: number, soft = false): VideoEncoderConfig => ({
  codec: CODECS[codec],
  ...size,
  bitrate: bits,
  framerate: FRAMES,
  latencyMode: 'realtime',
  hardwareAcceleration: soft ? 'prefer-software' : 'no-preference',
  ...(codec === 'h264' ? { avc: { format: 'annexb' as const } } : {}),
})

const SOUND: AudioEncoderConfig = {
  codec: 'opus', sampleRate: 48_000, numberOfChannels: 2, bitrate: 128_000, opus: { frameDuration: 10_000 },
}

/** What this computer can send, the best first. */
export async function offer(stream: MediaStream): Promise<TvOffer> {
  const all = (Object.keys(CODECS) as (keyof typeof CODECS)[]).map(async (it) => {
    const can = await VideoEncoder.isConfigSupported(picture(it, SIZE, 5e6)).catch(() => undefined)
    return can?.supported ? [it] : []
  })
  const codecs = (await Promise.all(all)).flat()
  const sound = !!stream.getAudioTracks().length && !!(await AudioEncoder.isConfigSupported(SOUND).catch(() => undefined))?.supported
  return { codecs, sound, ...SIZE, frames: FRAMES }
}

export class Cast {
  #stream: MediaStream
  #chosen: TvChosen
  #ended: (why: TvNow['end'] | 'failed') => void
  #over = false
  #now: TvNow = { wait: false, key: true, bits: 5e6, end: null }
  #pieces: Piece[] = []
  #sending = false

  #video: VideoEncoder | undefined
  #audio: AudioEncoder | undefined
  #is = { width: 0, height: 0, bits: 0, since: 0 }
  #soft = false
  /** A whole picture is on its way already. */
  #keyComes = false
  #last: VideoFrame | undefined
  #shown = 0
  #timer: ReturnType<typeof setInterval>

  constructor(stream: MediaStream, chosen: TvChosen, ended: (why: TvNow['end'] | 'failed') => void) {
    this.#stream = stream
    this.#chosen = chosen
    this.#ended = ended
    const [screen, sound] = [stream.getVideoTracks()[0]!, stream.getAudioTracks()[0]]
    void this.#watch(screen)
    if (sound && chosen.sound) void this.#listen(sound)
    this.#timer = setInterval(() => {
      if (performance.now() - this.#shown >= AGAIN && this.#last) this.#show(this.#last, now())
      // Rust also says whether the TV is still there.
      void this.#send()
    }, AGAIN)
  }

  stop(why: TvNow['end'] | 'failed' = 'stopped') {
    if (this.#over) return
    this.#over = true
    clearInterval(this.#timer)
    for (const it of this.#stream.getTracks()) it.stop()
    this.#last?.close()
    for (const it of [this.#video, this.#audio]) if (it?.state !== 'closed') it?.close()
    void tv.stop().catch(() => {})
    this.#ended(why)
  }

  async #watch(track: MediaStreamTrack) {
    const clock = new Clock()
    const reader = new MediaStreamTrackProcessor<VideoFrame>({ track }).readable.getReader()
    for (;;) {
      const { done, value: frame } = await reader.read()
      // The person stopped it in the window of the system, or closed what it was.
      if (done) return this.stop()
      if (this.#over) return frame.close()
      this.#last?.close()
      this.#last = frame.clone()
      this.#show(frame, clock.at(frame.timestamp, now()))
      frame.close()
    }
  }

  #show(frame: VideoFrame, time: number) {
    const busy = (this.#video?.encodeQueueSize ?? 0) > 2 || this.#pieces.length > 30
    if (this.#now.wait || busy) return
    const size = fit(frame.displayWidth, frame.displayHeight, this.#chosen)
    const { width, height, bits, since } = this.#is
    const other = size.width !== width || size.height !== height
    const far = Math.abs(this.#now.bits / bits - 1) > 0.2 && performance.now() - since > 2000
    if (!this.#video || other || far) this.#prepare(size)
    const keyFrame = this.#now.key && !this.#keyComes
    this.#keyComes ||= keyFrame
    this.#shown = performance.now()
    const again = new VideoFrame(frame, { timestamp: Math.round(time) })
    try {
      this.#video!.encode(again, { keyFrame })
    } catch (error) {
      this.#failed(error)
    }
    again.close()
  }

  #prepare(size: { width: number; height: number }) {
    this.#video ??= new VideoEncoder({
      output: (chunk) => {
        if (chunk.type === 'key') this.#keyComes = true
        this.#add(chunk, false)
      },
      error: (error) => this.#failed(error),
    })
    this.#is = { ...size, bits: this.#now.bits, since: performance.now() }
    this.#video.configure(picture(this.#chosen.codec, size, this.#now.bits, this.#soft))
  }

  /** Not every graphics card does what it promises. */
  #failed(error: unknown) {
    if (this.#over) return
    console.error('the screen cannot be encoded', error)
    if (this.#soft) return this.stop('failed')
    this.#soft = true
    this.#video = undefined
    this.#keyComes = false
    this.#now.key = true
  }

  async #listen(track: MediaStreamTrack) {
    const clock = new Clock()
    const encoder = new AudioEncoder({
      output: (chunk) => this.#add(chunk, true, clock.at(chunk.timestamp, now())),
      // The pictures go on.
      error: (error) => console.error('the sound cannot be encoded', error),
    })
    this.#audio = encoder
    const reader = new MediaStreamTrackProcessor<AudioData>({ track }).readable.getReader()
    for (;;) {
      const { done, value } = await reader.read()
      if (done) return
      if (this.#over || encoder.state === 'closed') return value.close()
      if (encoder.state === 'unconfigured') encoder.configure({ ...SOUND, sampleRate: value.sampleRate, numberOfChannels: value.numberOfChannels })
      encoder.encode(value)
      value.close()
    }
  }

  #add(chunk: EncodedVideoChunk | EncodedAudioChunk, sound: boolean, time = chunk.timestamp) {
    const data = new Uint8Array(chunk.byteLength)
    chunk.copyTo(data)
    this.#pieces.push({ sound, key: chunk.type === 'key', time, data })
    void this.#send()
  }

  /** One after the other, so that they arrive in order. */
  async #send() {
    if (this.#sending || this.#over) return
    this.#sending = true
    try {
      do {
        const pieces = this.#pieces
        this.#pieces = []
        const next = await tv.add(pack(pieces))
        if (pieces.some((it) => it.key && !it.sound)) this.#keyComes = false
        this.#now = next
        if (next.end) return this.stop(next.end)
      } while (this.#pieces.length && !this.#over)
    } catch (error) {
      console.error('the TV', error)
      this.stop('lost')
    } finally {
      this.#sending = false
    }
  }
}
