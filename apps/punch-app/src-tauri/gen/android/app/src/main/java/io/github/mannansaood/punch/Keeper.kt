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
 * says what runs and can stop it, or that paired devices reach this phone. It
 * does nothing else: the work is in Rust. Only used on the main thread.
 */
class Keeper : Service() {
  override fun onBind(intent: Intent?) = null

  /** The last start that came here. */
  private var last = 0

  override fun onStartCommand(intent: Intent?, flags: Int, id: Int): Int {
    last = id
    when (intent?.action) {
      STOP -> Phone.happened("stop")
      OFF -> Reach.set(this, false)
      else -> return keepOn()
    }
    if (running == null) stopSelf(id)
    return if (waits()) START_STICKY else START_NOT_STICKY
  }

  private fun waits() = running != null && Reach.isOn(this)

  private fun keepOn(): Int {
    val reach = Reach.isOn(this)
    val notices = Notices(this)
    // After Android ended the app, it starts this again without a word.
    if (wanted == null && reach) onlyWait(notices.waiting(false))
    // Android ends an app that does not do this after each start, also if
    // everything was over before the start came here.
    val notification = wanted ?: notices.nothing()
    try {
      startForeground(Notices.RUNNING, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE)
    } catch (error: IllegalStateException) {
      if (!isTooLate(error)) throw error
      wanted = null
      if (reach) notices.lost()
      stopSelf(last)
      return START_NOT_STICKY
    }
    running = this
    if (wanted == null) {
      end()
      return START_NOT_STICKY
    }
    stayAwake()
    // What ran is over if Android ends the app, because the connections are
    // gone. Being reachable is not.
    if (!reach) return START_NOT_STICKY
    notices.found()
    Phone.alone(this)
    return START_STICKY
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
    // Not if another start is on its way: Android ends an app that promised to
    // go on and does not. That start sees by itself that nothing is wanted.
    stopSelf(last)
  }

  override fun onDestroy() {
    lock?.release()
    lock = null
    if (running !== this) return
    // Android did this, and not `end`.
    running = null
    wanted = null
    Phone.happened("ended")
    ReachTile.seen?.show()
  }

  companion object {
    const val STOP = "stop"
    const val OFF = "off"

    private var running: Keeper? = null
    private var wanted: Notification? = null

    /** Whether `wanted` only says that paired devices reach this phone. */
    private var waiting = false
    private var awake = false

    private fun onlyWait(notification: Notification) {
      wanted = notification
      waiting = true
      // It would empty the battery. A call from outside wakes the phone up,
      // unless Android holds the network back.
      awake = false
    }

    /** Something runs. */
    fun keep(context: Context, notices: Notices, notice: JSONObject) {
      wanted = notices.running(notice)
      waiting = false
      awake = notice.getBoolean("awake")
      show(context, notices)
    }

    /** Nothing runs, but paired devices reach this phone. */
    fun wait(context: Context, notices: Notices, online: Boolean) {
      onlyWait(notices.waiting(online))
      show(context, notices)
    }

    /** What it says now, for a service that runs beside it. */
    fun notification() = wanted

    /** Whether Android lets the app go on now. */
    fun isOn() = wanted != null

    /** Like `wait`, before Rust knows anything about it. */
    fun begin(context: Context) {
      // Starting it again tells Android that it may not stay away.
      if (wanted == null) wait(context, Notices(context), false) else start(context)
    }

    private fun show(context: Context, notices: Notices) {
      val now = running ?: return start(context)
      wanted?.let { notices.show(it) }
      now.stayAwake()
    }

    private fun start(context: Context) {
      try {
        context.startForegroundService(Intent(context, Keeper::class.java))
      } catch (error: IllegalStateException) {
        // Android allows this only while the app is visible, or was just now.
        if (running == null) wanted = null
        throw if (isTooLate(error)) IOException("Android does not let the app go on now") else error
      }
    }

    private fun isTooLate(error: IllegalStateException) =
      Build.VERSION.SDK_INT >= Build.VERSION_CODES.S &&
        error is ForegroundServiceStartNotAllowedException

    fun rest() {
      wanted = null
      awake = false
      // One that is only starting sees that it is not wanted any more.
      running?.end()
    }

    /** What runs goes on. */
    fun stopWaiting() {
      if (waiting) rest()
    }
  }
}
