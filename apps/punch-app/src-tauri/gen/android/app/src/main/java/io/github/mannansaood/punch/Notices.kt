package io.github.mannansaood.punch

import android.Manifest
import android.app.Activity
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import org.json.JSONObject

/**
 * The notifications, in the words of `notice.rs`. A tap opens the app. The only
 * button stops what runs, or stops being reachable. Nothing here can answer a
 * question.
 */
class Notices(private val context: Context) {
  private val manager = context.getSystemService(NotificationManager::class.java)

  init {
    val low = NotificationManager.IMPORTANCE_LOW
    val high = NotificationManager.IMPORTANCE_HIGH
    val running = NotificationChannel(RUNS, context.getString(R.string.channel_running), low)
    val questions = NotificationChannel(ASKS, context.getString(R.string.channel_questions), high)
    val rings = NotificationChannel(RINGS, context.getString(R.string.channel_ring), high)
    running.setShowBadge(false)
    // `Ringer` plays it, because only that is also heard while the phone is silent.
    rings.setSound(null, null)
    manager.createNotificationChannels(listOf(running, questions, rings))
  }

  fun running(notice: JSONObject): Notification {
    val builder = builder(RUNS, notice).setCategory(Notification.CATEGORY_PROGRESS)
    if (!notice.isNull("percent")) builder.setProgress(100, notice.getInt("percent"), false)
    return permanent(builder, notice.getString("stop"), Keeper.STOP)
  }

  /**
   * Paired devices reach this phone. The words are not in `notice.rs`, because
   * Android wants to see them before Rust runs. They say nothing private.
   */
  fun waiting(online: Boolean): Notification {
    val text = if (online) R.string.reach_online else R.string.reach_offline
    val builder = plain(R.string.reach_title, text).setCategory(Notification.CATEGORY_SERVICE)
    return permanent(builder, context.getString(R.string.reach_stop), Keeper.OFF)
  }

  private fun permanent(builder: Notification.Builder, name: String, what: String): Notification {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
      builder.setForegroundServiceBehavior(Notification.FOREGROUND_SERVICE_IMMEDIATE)
    }
    val intent = Intent(context, Keeper::class.java).setAction(what)
    val stop = PendingIntent.getService(context, 0, intent, PendingIntent.FLAG_IMMUTABLE)
    return builder
      .setOngoing(true)
      .setOnlyAlertOnce(true)
      .addAction(Notification.Action.Builder(null, name, stop).build())
      .build()
  }

  /** Android did not let the app start by itself, and somebody relies on it. */
  fun lost() {
    val builder = plain(R.string.reach_lost, R.string.reach_lost_note).setAutoCancel(true)
    manager.notify(LOST, builder.build())
  }

  fun found() = manager.cancel(LOST)

  fun show(running: Notification) = manager.notify(RUNNING, running)

  /** For a start that came too late. It is gone at once. */
  fun nothing(): Notification =
    Notification.Builder(context, RUNS).setSmallIcon(R.drawable.notice).build()

  fun ringing(name: String) {
    val stop = PendingIntent.getBroadcast(
      context, 0, Intent(context, Silence::class.java), PendingIntent.FLAG_IMMUTABLE
    )
    val builder = { text: String ->
      Notification.Builder(context, RINGS)
        .setSmallIcon(R.drawable.notice)
        .setContentTitle(context.getString(R.string.ring_title))
        .setContentText(text)
        .setCategory(Notification.CATEGORY_ALARM)
        .addAction(Notification.Action.Builder(null, context.getString(R.string.ring_stop), stop).build())
        .setDeleteIntent(stop)
    }
    val locked = builder(context.getString(R.string.ring_private)).build()
    val shown = builder(context.getString(R.string.ring_text, name))
      .setVisibility(Notification.VISIBILITY_PRIVATE)
      .setPublicVersion(locked)
      .setContentIntent(open())
    manager.notify(RINGING, shown.build())
  }

  fun silent() = manager.cancel(RINGING)

  /** Questions that ended. The call to show one may come after that. */
  private val over = HashSet<String>()

  @Synchronized
  fun ask(id: String, notice: JSONObject) {
    if (id in over) return
    val builder = builder(ASKS, notice).setCategory(Notification.CATEGORY_CALL)
    manager.notify(id, QUESTION, builder.setAutoCancel(true).build())
  }

  @Synchronized
  fun forget(id: String) {
    over.add(id)
    manager.cancel(id, QUESTION)
  }

  /** Rust forgets what it said when the process ends. What it said then stays. */
  private val process = System.currentTimeMillis().toString()

  /** Files that nobody was asked about, all since the last one was dismissed. */
  fun arrived(notice: JSONObject) =
    // A group of its own. Otherwise Android puts it together with "Punch stays
    // reachable", and a tap on both opens the app and leaves this one there.
    manager.notify(process, ARRIVED, builder(RUNS, notice).setGroup("arrived").setAutoCancel(true).build())

  fun isArrivedShown() =
    manager.activeNotifications.any { it.id == ARRIVED && it.tag == process }

  /** From before this process. */
  fun forgetAll() = manager.activeNotifications.filter { it.id == QUESTION }
    .forEach { manager.cancel(it.tag, it.id) }

  private fun builder(channel: String, notice: JSONObject): Notification.Builder {
    // What a locked phone shows has no names.
    val locked = Notification.Builder(context, channel)
      .setSmallIcon(R.drawable.notice)
      .setContentTitle(notice.getString("locked_title"))
      .setContentText(notice.getString("locked_text"))
      .build()
    return Notification.Builder(context, channel)
      .setSmallIcon(R.drawable.notice)
      .setContentTitle(notice.getString("title"))
      .setContentText(notice.getString("text"))
      .setVisibility(Notification.VISIBILITY_PRIVATE)
      .setPublicVersion(locked)
      .setContentIntent(open())
  }

  private fun plain(title: Int, text: Int) = Notification.Builder(context, RUNS)
    .setSmallIcon(R.drawable.notice)
    .setContentTitle(context.getString(title))
    .setContentText(context.getString(text))
    .setVisibility(Notification.VISIBILITY_PUBLIC)
    .setContentIntent(open())

  private fun open(): PendingIntent {
    val app = Intent(context, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    return PendingIntent.getActivity(context, 0, app, PendingIntent.FLAG_IMMUTABLE)
  }

  /** Asks once. Without it, everything works, but nobody sees that it runs. */
  fun request(activity: Activity) {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return
    val wanted = Manifest.permission.POST_NOTIFICATIONS
    if (activity.checkSelfPermission(wanted) == PackageManager.PERMISSION_GRANTED) return
    val settings = context.getSharedPreferences("notices", Context.MODE_PRIVATE)
    if (settings.getBoolean("asked", false)) return
    settings.edit().putBoolean("asked", true).apply()
    (activity as? MainActivity)?.requestPermissions(arrayOf(wanted)) {}
  }

  companion object {
    const val RUNNING = 1
    private const val QUESTION = 2
    private const val LOST = 3
    private const val ARRIVED = 4
    private const val RINGING = 5
    private const val RINGS = "rings"
    private const val RUNS = "running"
    private const val ASKS = "questions"

    fun restart(context: Context): Intent =
      Intent(context, MainActivity::class.java)
        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK)
  }
}
