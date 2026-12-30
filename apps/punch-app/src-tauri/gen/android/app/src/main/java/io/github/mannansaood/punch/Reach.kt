package io.github.mannansaood.punch

import android.annotation.SuppressLint
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.os.Build
import android.service.quicksettings.Tile
import android.service.quicksettings.TileService
import java.io.IOException

/**
 * Whether paired devices reach this phone while the app is not open. Off until a
 * person agrees to the question of Punch, which says what it costs.
 */
object Reach {
  private const val ON = "on"
  private const val AGREED = "agreed"

  private fun kept(context: Context) = context.getSharedPreferences("reach", Context.MODE_PRIVATE)

  fun isOn(context: Context) = kept(context).getBoolean(ON, false)

  /** Whether the question was answered with yes at some point. */
  fun isKnown(context: Context) = kept(context).getBoolean(AGREED, false)

  /**
   * On the main thread. Only turn it on if somebody agreed. Throws if Android
   * does not let it start now; then it starts when the app is visible again.
   */
  fun set(context: Context, on: Boolean) {
    val change = kept(context).edit().putBoolean(ON, on)
    if (on) change.putBoolean(AGREED, true)
    change.commit()
    Phone.happened("reach")
    try {
      if (on) Keeper.begin(context) else Keeper.stopWaiting()
    } finally {
      ReachTile.seen?.show()
    }
  }
}

/** After a restart of the phone, and after an update of the app. */
class Starter : BroadcastReceiver() {
  override fun onReceive(context: Context, intent: Intent) {
    val known = setOf(Intent.ACTION_BOOT_COMPLETED, Intent.ACTION_MY_PACKAGE_REPLACED)
    if (intent.action !in known || !Reach.isOn(context)) return
    try {
      Keeper.begin(context)
    } catch (_: IOException) {
      Notices(context).lost()
    }
  }
}

/**
 * The tile in the quick settings. It turns staying reachable off at once, also on
 * a locked phone. Turning it on needs an unlocked one, and the first time the
 * question in the app.
 */
class ReachTile : TileService() {
  override fun onStartListening() {
    seen = this
    // Android or somebody may have ended the app. Then this is a chance to go on.
    if (Reach.isOn(this) && !Keeper.isOn()) {
      try {
        Keeper.begin(this)
      } catch (_: IOException) {
        // The tile says so.
      }
    }
    show()
  }

  override fun onStopListening() {
    if (seen === this) seen = null
  }

  private fun isOn() = Reach.isOn(this) && Keeper.isOn()

  override fun onClick() = if (isOn()) Reach.set(this, false) else unlockAndRun { turnOn() }

  private fun turnOn() {
    if (!Reach.isKnown(this)) {
      Phone.happened("ask")
      return open()
    }
    try {
      Reach.set(this, true)
    } catch (_: IOException) {
      // Android only allows it while the app is visible.
      open()
    }
  }

  /** What is true, and not what somebody wants. */
  fun show() {
    val tile = qsTile ?: return
    tile.state = if (isOn()) Tile.STATE_ACTIVE else Tile.STATE_INACTIVE
    val text = when {
      isOn() -> R.string.reach_on
      Reach.isOn(this) -> R.string.reach_open
      else -> R.string.reach_off
    }
    tile.subtitle = getString(text)
    tile.updateTile()
  }

  // The new way only exists since Android 14.
  @Suppress("DEPRECATION")
  @SuppressLint("StartActivityAndCollapseDeprecated")
  private fun open() {
    val app = Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
      return startActivityAndCollapse(app)
    }
    startActivityAndCollapse(PendingIntent.getActivity(this, 0, app, PendingIntent.FLAG_IMMUTABLE))
  }

  companion object {
    /** The one that somebody sees right now. */
    @SuppressLint("StaticFieldLeak")
    var seen: ReachTile? = null
      private set
  }
}
