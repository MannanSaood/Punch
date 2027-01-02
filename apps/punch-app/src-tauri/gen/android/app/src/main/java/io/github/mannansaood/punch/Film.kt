package io.github.mannansaood.punch

import android.content.Context
import android.hardware.display.DisplayManager
import android.hardware.display.VirtualDisplay
import android.media.MediaCodec
import android.media.MediaCodecInfo.CodecCapabilities
import android.media.MediaCodecInfo.EncoderCapabilities
import android.media.MediaCodecInfo.VideoCapabilities
import android.media.MediaFormat
import android.media.projection.MediaProjection
import android.os.Bundle
import android.os.Handler
import android.os.HandlerThread
import android.util.Size
import android.view.Surface
import android.view.WindowManager
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Turns the screen into H.264 for `Screen`, as large as it fits into `room`.
 * Everything but the pictures happens on the main thread.
 */
class Film(
  private val context: Context,
  projection: MediaProjection,
  private var room: Size,
  private val broken: () -> Unit,
) {
  private val main = Handler(context.mainLooper)
  private val thread = HandlerThread("punch-film").apply { start() }
  private val work = Handler(thread.looper)
  private val dots = context.resources.configuration.densityDpi

  private var bits = 3_000_000
  private var screen = bounds()
  private var reel = try {
    Reel(screen)
  } catch (error: Exception) {
    thread.quitSafely()
    throw error
  }

  // Android 14 allows only one of these for each yes, so it stays when the phone
  // is turned.
  private val display: VirtualDisplay = try {
    checkNotNull(projection.createVirtualDisplay(
      "Punch", reel.size.width, reel.size.height, dots,
      DisplayManager.VIRTUAL_DISPLAY_FLAG_AUTO_MIRROR, reel.surface, null, null
    ))
  } catch (error: Exception) {
    reel.end()
    thread.quitSafely()
    throw error
  }

  private fun bounds() = context.getSystemService(WindowManager::class.java)
    .maximumWindowMetrics.bounds.let { Size(it.width(), it.height()) }

  /** The phone was turned or unfolded. */
  fun fit() {
    val now = bounds()
    if (now != screen) change(now, room)
  }

  /** Whoever shows it takes no more than that. */
  fun setRoom(wanted: Size) {
    if (wanted != room) change(screen, wanted)
  }

  private fun change(now: Size, wanted: Size) {
    screen = now
    room = wanted
    val old = reel
    try {
      reel = Reel(now)
    } catch (_: Exception) {
      // Some phones have only one encoder of this kind.
      main.post(broken)
      return
    }
    display.resize(reel.size.width, reel.size.height, dots)
    display.surface = reel.surface
    old.end()
  }

  fun setBits(wanted: Int) {
    bits = wanted
    reel.set(Bundle().apply { putInt(MediaCodec.PARAMETER_KEY_VIDEO_BITRATE, wanted) })
  }

  fun whole() {
    reel.set(Bundle().apply { putInt(MediaCodec.PARAMETER_KEY_REQUEST_SYNC_FRAME, 0) })
    // While nothing moves on the screen, there would be no next picture.
    display.surface = null
    display.surface = reel.surface
  }

  fun end() {
    display.release()
    reel.end()
    thread.quitSafely()
  }

  /** One encoder, for one size. */
  private inner class Reel(screen: Size) {
    private val codec = MediaCodec.createEncoderByType(MediaFormat.MIMETYPE_VIDEO_AVC)
    private val over = AtomicBoolean(false)

    /** What a decoder needs to know before the first picture. */
    private var start = ByteArray(0)

    val size: Size = orRelease { fitting(screen, room, checkNotNull(abilities().videoCapabilities)) }

    val surface: Surface = orRelease {
      codec.setCallback(Pictures(), work)
      codec.configure(format(abilities()), null, null, MediaCodec.CONFIGURE_FLAG_ENCODE)
      codec.createInputSurface().also { codec.start() }
    }

    private fun abilities() = codec.codecInfo.getCapabilitiesForType(MediaFormat.MIMETYPE_VIDEO_AVC)

    private fun <T> orRelease(work: () -> T): T = try {
      work()
    } catch (error: Exception) {
      codec.release()
      throw error
    }

    private fun format(can: CodecCapabilities) =
      MediaFormat.createVideoFormat(MediaFormat.MIMETYPE_VIDEO_AVC, size.width, size.height).apply {
        setInteger(MediaFormat.KEY_COLOR_FORMAT, CodecCapabilities.COLOR_FormatSurface)
        setInteger(MediaFormat.KEY_BIT_RATE, bits)
        setInteger(MediaFormat.KEY_FRAME_RATE, RATE)
        setFloat(MediaFormat.KEY_MAX_FPS_TO_ENCODER, RATE.toFloat())
        // They are large. Another one only comes when somebody needs it.
        setInteger(MediaFormat.KEY_I_FRAME_INTERVAL, 60)
        setInteger(MediaFormat.KEY_MAX_B_FRAMES, 0)
        setInteger(MediaFormat.KEY_PRIORITY, 0)
        setInteger(MediaFormat.KEY_LATENCY, 1)
        // The last picture becomes sharp after everything has stopped moving.
        setLong(MediaFormat.KEY_REPEAT_PREVIOUS_FRAME_AFTER, 100_000)
        val even = EncoderCapabilities.BITRATE_MODE_CBR
        if (can.encoderCapabilities?.isBitrateModeSupported(even) == true) setInteger(MediaFormat.KEY_BITRATE_MODE, even)
      }

    fun set(what: Bundle) {
      if (!over.get()) codec.setParameters(what)
    }

    fun end() {
      if (!over.compareAndSet(false, true)) return
      // Not in the middle of a picture.
      work.post {
        codec.release()
        surface.release()
      }
    }

    private inner class Pictures : MediaCodec.Callback() {
      override fun onInputBufferAvailable(codec: MediaCodec, index: Int) = Unit
      override fun onOutputFormatChanged(codec: MediaCodec, format: MediaFormat) = Unit

      override fun onError(codec: MediaCodec, error: MediaCodec.CodecException) {
        if (!over.get()) main.post(broken)
      }

      override fun onOutputBufferAvailable(codec: MediaCodec, index: Int, info: MediaCodec.BufferInfo) {
        if (over.get()) return
        val data = ByteArray(info.size)
        codec.getOutputBuffer(index)?.apply {
          position(info.offset)
          get(data)
        }
        codec.releaseOutputBuffer(index, false)
        if (info.flags and MediaCodec.BUFFER_FLAG_CODEC_CONFIG != 0) {
          start = data
          return
        }
        if (data.isEmpty()) return
        val whole = info.flags and MediaCodec.BUFFER_FLAG_KEY_FRAME != 0
        // This waits if the network is slow, and the encoder leaves pictures out.
        Phone.pictured(if (whole) start + data else data, whole, size.width, size.height, info.presentationTimeUs)
      }
    }
  }

  companion object {
    private const val RATE = 30

    private fun fitting(screen: Size, room: Size, can: VideoCapabilities): Size {
      var scale = minOf(1.0, room.width.toDouble() / screen.width, room.height.toDouble() / screen.height)
      while (true) {
        val size = Size(
          round(screen.width * scale, can.widthAlignment),
          round(screen.height * scale, can.heightAlignment),
        )
        if (can.areSizeAndRateSupported(size.width, size.height, RATE.toDouble()) || scale < 0.2) return size
        scale *= 0.8
      }
    }

    private fun round(length: Double, step: Int): Int {
      val even = maxOf(step, 2)
      return maxOf((length / even).toInt(), 1) * even
    }
  }
}
