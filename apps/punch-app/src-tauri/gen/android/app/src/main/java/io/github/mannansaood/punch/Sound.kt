package io.github.mannansaood.punch

import android.annotation.SuppressLint
import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioPlaybackCaptureConfiguration
import android.media.AudioRecord
import android.media.MediaCodec
import android.media.MediaFormat
import android.media.projection.MediaProjection
import kotlin.concurrent.thread

/**
 * Turns what apps play into Opus for `Screen`. Never the microphone and no calls,
 * and nothing from apps that forbid it. The phone goes on playing it as well.
 *
 * Android calls this recording audio, and wants the permission for that.
 */
@SuppressLint("MissingPermission")
class Sound(projection: MediaProjection) {
  @Volatile
  private var over = false

  private val record = AudioRecord.Builder()
    .setAudioFormat(
      AudioFormat.Builder()
        .setSampleRate(RATE)
        .setEncoding(AudioFormat.ENCODING_PCM_16BIT)
        .setChannelMask(AudioFormat.CHANNEL_IN_STEREO)
        .build()
    )
    .setBufferSizeInBytes(PIECE * 8)
    .setAudioPlaybackCaptureConfig(
      AudioPlaybackCaptureConfiguration.Builder(projection)
        .addMatchingUsage(AudioAttributes.USAGE_MEDIA)
        .addMatchingUsage(AudioAttributes.USAGE_GAME)
        .addMatchingUsage(AudioAttributes.USAGE_UNKNOWN)
        .build()
    )
    .build()

  init {
    thread(name = "punch-sound") { listen() }
  }

  fun end() {
    over = true
  }

  private fun listen() {
    var codec: MediaCodec? = null
    try {
      codec = MediaCodec.createEncoderByType(MediaFormat.MIMETYPE_AUDIO_OPUS)
      val format = MediaFormat.createAudioFormat(MediaFormat.MIMETYPE_AUDIO_OPUS, RATE, 2)
      format.setInteger(MediaFormat.KEY_BIT_RATE, 128_000)
      format.setInteger(MediaFormat.KEY_MAX_INPUT_SIZE, PIECE)
      codec.configure(format, null, null, MediaCodec.CONFIGURE_FLAG_ENCODE)
      codec.start()
      record.startRecording()
      encode(codec)
    } catch (_: IllegalStateException) {
      // The screen is still shown without it.
    } catch (_: java.io.IOException) {
      // This phone has no Opus.
    } finally {
      codec?.release()
      record.release()
    }
  }

  private fun encode(codec: MediaCodec) {
    val piece = ByteArray(PIECE)
    val info = MediaCodec.BufferInfo()
    // The encoder only remembers the time of the first one.
    val times = ArrayDeque<Long>()
    var time = now()
    var quiet = 0
    while (!over) {
      var filled = 0
      while (filled < PIECE) {
        // This waits for it. While nothing plays, zeros come.
        val read = record.read(piece, filled, PIECE - filled)
        if (read <= 0) return
        filled += read
      }
      // The pictures have the clock of the system, and this one runs a little
      // faster or slower.
      time += PIECE_TIME
      val late = now() - time
      if (late > APART) time += late
      if (late < -APART) {
        time -= PIECE_TIME
        continue
      }
      quiet = if (piece.all { it == 0.toByte() }) quiet + 1 else 0
      if (quiet <= ECHO) {
        val index = codec.dequeueInputBuffer(WAIT)
        if (index >= 0) {
          codec.getInputBuffer(index)?.put(piece)
          codec.queueInputBuffer(index, 0, PIECE, time, 0)
          times.addLast(time)
        }
      }
      while (true) {
        val index = codec.dequeueOutputBuffer(info, 0)
        if (index == MediaCodec.INFO_TRY_AGAIN_LATER) break
        if (index < 0) continue
        val data = ByteArray(info.size)
        codec.getOutputBuffer(index)?.apply {
          position(info.offset)
          get(data)
        }
        codec.releaseOutputBuffer(index, false)
        val isSound = info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG == 0
        if (isSound && data.isNotEmpty() && !over) Phone.sounded(data, times.removeFirstOrNull() ?: time)
      }
    }
  }

  companion object {
    private const val RATE = 48_000

    /** 20 ms, with two channels of 2 bytes each. */
    private const val PIECE = RATE / 50 * 2 * 2

    private const val PIECE_TIME = 20_000L

    /** More than what waits in `record`. */
    private const val APART = 200_000L

    private fun now() = System.nanoTime() / 1000

    /** Nothing is sent after so many quiet ones. */
    private const val ECHO = 25
    private const val WAIT = 20_000L
  }
}
