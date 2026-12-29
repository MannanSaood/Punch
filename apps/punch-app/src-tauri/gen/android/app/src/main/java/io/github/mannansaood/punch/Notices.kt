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
 * button stops what runs. Nothing here can answer a question.
 */
class Notices(private val context: Context) {
  private val manager = context.getSystemService(NotificationManager::class.java)

  init {
    val low = NotificationManager.IMPORTANCE_LOW
    val high = NotificationManager.IMPORTANCE_HIGH
    val running = NotificationChannel(RUNS, context.getString(R.string.channel_running), low)
    val questions = NotificationChannel(ASKS, context.getString(R.string.channel_questions), high)
    running.setShowBadge(false)
    manager.createNotificationChannels(listOf(running, questions))
  }

  fun running(notice: JSONObject): Notification {
    val builder = builder(RUNS, notice)
      .setOngoing(true)
      .setOnlyAlertOnce(true)
      .setCategory(Notification.CATEGORY_PROGRESS)
    if (!notice.isNull("percent")) builder.setProgress(100, notice.getInt("percent"), false)
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
      builder.setForegroundServiceBehavior(Notification.FOREGROUND_SERVICE_IMMEDIATE)
    }
    val intent = Intent(context, Keeper::class.java).setAction(Keeper.STOP)
    val stop = PendingIntent.getService(context, 0, intent, PendingIntent.FLAG_IMMUTABLE)
    return builder
      .addAction(Notification.Action.Builder(null, notice.getString("stop"), stop).build())
      .build()
  }

  fun show(running: Notification) = manager.notify(RUNNING, running)

  /** For a start that came too late. It is gone at once. */
  fun nothing(): Notification =
    Notification.Builder(context, RUNS).setSmallIcon(R.drawable.notice).build()

  fun ask(id: String, notice: JSONObject) {
    val builder = builder(ASKS, notice).setCategory(Notification.CATEGORY_CALL)
    manager.notify(id, QUESTION, builder.setAutoCancel(true).build())
  }

  fun forget(id: String) = manager.cancel(id, QUESTION)

  private fun builder(channel: String, notice: JSONObject): Notification.Builder {
    // What a locked phone shows has no names.
    val locked = Notification.Builder(context, channel)
      .setSmallIcon(R.drawable.notice)
      .setContentTitle(notice.getString("locked_title"))
      .setContentText(notice.getString("locked_text"))
      .build()
    val open = Intent(context, MainActivity::class.java)
      .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
    return Notification.Builder(context, channel)
      .setSmallIcon(R.drawable.notice)
      .setContentTitle(notice.getString("title"))
      .setContentText(notice.getString("text"))
      .setVisibility(Notification.VISIBILITY_PRIVATE)
      .setPublicVersion(locked)
      .setContentIntent(PendingIntent.getActivity(context, 0, open, PendingIntent.FLAG_IMMUTABLE))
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
    private const val RUNS = "running"
    private const val ASKS = "questions"

    fun restart(context: Context): Intent =
      Intent(context, MainActivity::class.java)
        .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK)
  }
}
