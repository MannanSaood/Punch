// Nothing of the screen of whoever runs a test: a drawn picture and a tone, as
// what a person chose to show. The number of each picture is in its left half, as
// 8 black or white fields.
export const drawn = `navigator.mediaDevices.getDisplayMedia = async () => {
  const canvas = Object.assign(document.createElement('canvas'), { width: 1280, height: 720 })
  const draw = canvas.getContext('2d', { willReadFrequently: true })
  let number = 0
  setInterval(() => {
    number += 1
    draw.fillStyle = 'hsl(' + number * 3 + ' 60% 50%)'
    draw.fillRect(640, 0, 640, 720)
    for (let bit = 0; bit < 8; bit += 1) {
      draw.fillStyle = (number >> bit) & 1 ? '#fff' : '#000'
      draw.fillRect(0, bit * 90, 640, 90)
    }
  }, 33)
  const sound = new AudioContext({ sampleRate: 48000 })
  const [tone, to] = [sound.createOscillator(), sound.createMediaStreamDestination()]
  tone.connect(to)
  tone.start()
  return new MediaStream([...canvas.captureStream(30).getTracks(), ...to.stream.getTracks()])
}`

/** Makes the pictures of a pretended phone, red above and blue below, as the page
 * for that gets them. */
export const encoded = `async (count) => {
  const canvas = Object.assign(document.createElement('canvas'), { width: 360, height: 800 })
  const draw = canvas.getContext('2d')
  draw.fillStyle = '#c00'
  draw.fillRect(0, 0, 360, 400)
  draw.fillStyle = '#00c'
  draw.fillRect(0, 400, 360, 400)
  const all = []
  let broken
  const encoder = new VideoEncoder({
    output: (it) => {
      const message = new Uint8Array(5 + it.byteLength)
      message.set([it.type === 'key' ? 1 : 0, 1, 104, 3, 32])
      it.copyTo(message.subarray(5))
      all.push(message)
    },
    error: (it) => (broken = it),
  })
  encoder.configure({ codec: 'avc1.42e01f', width: 360, height: 800, bitrate: 1e6, latencyMode: 'realtime', avc: { format: 'annexb' } })
  for (let it = 0; it < count; it += 1) {
    const frame = new VideoFrame(canvas, { timestamp: it * 33333 })
    encoder.encode(frame, { keyFrame: it === 0 })
    frame.close()
  }
  await encoder.flush()
  // Hardly to be heard, should somebody sit next to it.
  const quiet = new AudioEncoder({
    output: (it) => {
      const message = new Uint8Array(1 + it.byteLength)
      message[0] = 2
      it.copyTo(message.subarray(1))
      all.push(message)
    },
    error: (it) => (broken = it),
  })
  quiet.configure({ codec: 'opus', sampleRate: 48000, numberOfChannels: 2, bitrate: 128000, opus: { frameDuration: 20000 } })
  for (let it = 0; it < count; it += 1) {
    const data = Float32Array.from({ length: 1920 }, (_, at) => 0.01 * Math.sin(((it * 960 + (at % 960)) * 440 * 2 * Math.PI) / 48000))
    const sound = new AudioData({ format: 'f32-planar', sampleRate: 48000, numberOfFrames: 960, numberOfChannels: 2, timestamp: it * 20000, data })
    quiet.encode(sound)
    sound.close()
  }
  await quiet.flush()
  if (broken) throw broken
  return all
}`

/** From now on, `heard` has the loudest value of each piece that is played. */
export const hears = `window.heard = []
const play = AudioBufferSourceNode.prototype.start
AudioBufferSourceNode.prototype.start = function (...when) {
  heard.push(Math.max(...this.buffer.getChannelData(0)))
  return play.apply(this, when)
}`
