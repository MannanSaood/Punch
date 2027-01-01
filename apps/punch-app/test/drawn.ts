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
