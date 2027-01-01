package io.github.mannansaood.punch

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.media.AudioAttributes
import android.media.AudioManager
import android.media.MediaPlayer
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.os.SystemClock
import android.provider.Settings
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

  /** After a person stopped it, nobody makes it ring for this long. */
  private const val QUIET = 5 * 60_000L
  private var quietUntil = 0L

  /** How loud alarms were before. On disk, in case this process ends first. */
  private const val VOLUME = "volume"
  private fun kept(context: Context) = context.getSharedPreferences("ringer", Context.MODE_PRIVATE)

  private var here: Context? = null
  private val end = Runnable { here?.let(::quiet) }

  /** The phone may have no sound of one kind, or keep it where Punch cannot read. */
  private val sounds = listOf(
    Settings.System.DEFAULT_ALARM_ALERT_URI,
    Settings.System.DEFAULT_RINGTONE_URI,
    Settings.System.DEFAULT_NOTIFICATION_URI,
  )

  fun start(context: Context, notices: Notices, name: String) {
    if (SystemClock.elapsedRealtime() < quietUntil) throw IOException("somebody here just stopped it")
    quiet(context)
    here = context
    var problem: Exception? = null
    val next = sounds.firstNotNullOfOrNull {
      try {
        prepare(context, it)
      } catch (error: Exception) {
        problem = error
        null
      }
    } ?: throw IOException("this phone could not play a sound", problem)
    louder(context)
    next.start()
    player = next
    main.postDelayed(end, TIME)
    notices.ringing(name)
  }

  private fun prepare(context: Context, sound: Uri): MediaPlayer {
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
      return next
    } catch (error: Exception) {
      next.release()
      throw error
    }
  }

  /** A person found the phone, or does not want to hear it. */
  fun stop(context: Context) {
    if (player != null) quietUntil = SystemClock.elapsedRealtime() + QUIET
    quiet(context)
  }

  /** Also cleans up after an earlier process that ended while it rang. */
  fun quiet(context: Context) {
    main.removeCallbacks(end)
    player?.release()
    player = null
    quieter(context)
    Notices(context).silent()
  }

  private fun louder(context: Context) {
    val audio = context.getSystemService(AudioManager::class.java)
    val stream = AudioManager.STREAM_ALARM
    // Before it changes, and not only soon: Android may end the process.
    kept(context).edit().putInt(VOLUME, audio.getStreamVolume(stream)).commit()
    try {
      audio.setStreamVolume(stream, audio.getStreamMaxVolume(stream), 0)
    } catch (_: SecurityException) {
      // "Do not disturb" is on in a way that allows no change.
    }
  }

  private fun quieter(context: Context) {
    val volume = kept(context).getInt(VOLUME, -1)
    if (volume < 0) return
    kept(context).edit().remove(VOLUME).commit()
    try {
      context.getSystemService(AudioManager::class.java).setStreamVolume(AudioManager.STREAM_ALARM, volume, 0)
    } catch (_: SecurityException) {
    }
  }
}

/** The button of the notification, or swiping it away. Only Punch can send this. */
class Silence : BroadcastReceiver() {
  override fun onReceive(context: Context, intent: Intent) = Ringer.stop(context.applicationContext)
}
