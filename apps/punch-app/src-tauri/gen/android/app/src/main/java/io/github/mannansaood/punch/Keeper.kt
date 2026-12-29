package io.github.mannansaood.punch

import android.app.ForegroundServiceStartNotAllowedException
import android.app.Notification
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.PowerManager
import org.json.JSONObject
import java.io.IOException

/**
 * Lets everything go on while the app is not visible, with a notification that
 * says what runs and can stop it. It does nothing else: the work is in Rust.
 * Only used on the main thread.
 */
class Keeper : Service() {
  override fun onBind(intent: Intent?) = null

  override fun onStartCommand(intent: Intent?, flags: Int, id: Int): Int {
    if (intent?.action == STOP) {
      onStop()
      if (running == null) stopSelf()
      return START_NOT_STICKY
    }
    // Android ends an app that does not do this after each start, also if
    // everything was over before the start came here.
    val notification = wanted ?: Notices(this).nothing()
    startForeground(Notices.RUNNING, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE)
    running = this
    if (wanted == null) end() else stayAwake()
    // If Android ends the app, the connections are gone. Nothing could go on.
    return START_NOT_STICKY
  }

  private var lock: PowerManager.WakeLock? = null

  private fun stayAwake() {
    if (awake == (lock != null)) return
    lock?.release()
    lock = null
    if (!awake) return
    val power = getSystemService(PowerManager::class.java)
    lock = power.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "punch:running").apply { acquire() }
  }

  private fun end() {
    running = null
    stopForeground(STOP_FOREGROUND_REMOVE)
    stopSelf()
  }

  override fun onDestroy() {
    lock?.release()
    lock = null
    if (running === this) running = null
  }

  companion object {
    const val STOP = "stop"

    /** Somebody tapped the button in the notification. */
    var onStop: () -> Unit = {}

    private var running: Keeper? = null
    private var wanted: Notification? = null
    private var awake = false

    fun keep(context: Context, notices: Notices, notice: JSONObject) {
      val notification = notices.running(notice)
      val first = wanted == null
      wanted = notification
      awake = notice.getBoolean("awake")
      val now = running
      if (now != null) {
        notices.show(notification)
        now.stayAwake()
      } else if (first) start(context)
    }

    private fun start(context: Context) {
      try {
        context.startForegroundService(Intent(context, Keeper::class.java))
      } catch (error: IllegalStateException) {
        // Android allows this only while the app is visible, or was just now.
        wanted = null
        val late = Build.VERSION.SDK_INT >= Build.VERSION_CODES.S &&
          error is ForegroundServiceStartNotAllowedException
        throw if (late) IOException("Android does not let the app go on now") else error
      }
    }

    fun rest() {
      wanted = null
      awake = false
      // One that is only starting sees that it is not wanted any more.
      running?.end()
    }
  }
}
