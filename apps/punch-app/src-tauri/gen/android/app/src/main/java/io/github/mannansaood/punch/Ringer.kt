package io.github.mannansaood.punch

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.media.AudioAttributes
import android.media.AudioManager
import android.media.MediaPlayer
import android.media.RingtoneManager
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import java.io.IOException

/**
 * Makes the phone ring because a paired device looks for it, also if it is
 * silent: it counts as an alarm. Rust asked whether that device may. It ends by
 * itself, with a button, or when Punch is opened. Only used on the main thread.
 */
object Ringer {
  private const val TIME = 30_000L
  private val main = Handler(Looper.getMainLooper())
  private var player: MediaPlayer? = null

  /** How loud alarms were before. */
  private var before: Int? = null
  private val end = Runnable { now?.let(::stop) }
  private var now: Context? = null

  fun start(context: Context, notices: Notices, name: String) {
    stop(context)
    now = context
    val audio = context.getSystemService(AudioManager::class.java)
    val sound = listOf(RingtoneManager.TYPE_ALARM, RingtoneManager.TYPE_RINGTONE)
      .firstNotNullOfOrNull { RingtoneManager.getActualDefaultRingtoneUri(context, it) }
      ?: throw IOException("this phone has no sound for it")
    val next = MediaPlayer()
    try {
      next.setAudioAttributes(
        AudioAttributes.Builder()
          .setUsage(AudioAttributes.USAGE_ALARM)
          .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
          .build()
      )
      next.setDataSource(context, sound)
      next.setWakeMode(context, PowerManager.PARTIAL_WAKE_LOCK)
      next.isLooping = true
      next.prepare()
      louder(audio)
      next.start()
    } catch (error: Exception) {
      next.release()
      quieter(audio)
      throw IOException("this phone could not play a sound", error)
    }
    player = next
    main.postDelayed(end, TIME)
    notices.ringing(name)
  }

  fun stop(context: Context) {
    val last = player ?: return
    player = null
    main.removeCallbacks(end)
    last.release()
    quieter(context.getSystemService(AudioManager::class.java))
    Notices(context).silent()
  }

  private fun louder(audio: AudioManager) {
    val stream = AudioManager.STREAM_ALARM
    val now = audio.getStreamVolume(stream)
    try {
      audio.setStreamVolume(stream, audio.getStreamMaxVolume(stream), 0)
      before = now
    } catch (_: SecurityException) {
      // "Do not disturb" is on in a way that allows no change.
    }
  }

  private fun quieter(audio: AudioManager) {
    val volume = before ?: return
    before = null
    try {
      audio.setStreamVolume(AudioManager.STREAM_ALARM, volume, 0)
    } catch (_: SecurityException) {
    }
  }
}

/** The button of the notification, or swiping it away. Only Punch can send this. */
class Silence : BroadcastReceiver() {
  override fun onReceive(context: Context, intent: Intent) = Ringer.stop(context.applicationContext)
}
