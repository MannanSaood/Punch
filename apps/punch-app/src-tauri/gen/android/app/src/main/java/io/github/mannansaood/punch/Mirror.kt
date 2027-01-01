package io.github.mannansaood.punch

import android.app.Notification
import android.app.NotificationManager
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.PowerManager
import android.os.Process
import android.provider.Settings
import android.service.notification.NotificationListenerService
import android.service.notification.StatusBarNotification
import org.json.JSONObject

/**
 * Hands notifications of other apps to Rust, which sends them to the computers
 * that somebody chose. Android only connects it after a person allowed that in
 * its settings, and here it lets go again while no computer gets any.
 */
class Mirror : NotificationListenerService() {
  /** What was last said for each, because many are posted again unchanged. */
  private val said = object : LinkedHashMap<String, Int>() {
    override fun removeEldestEntry(eldest: Map.Entry<String, Int>) = size > 200
  }

  override fun onListenerConnected() {
    if (!isOn(this)) return requestUnbind()
    now = this
    // Android may have started the app only for this.
    Phone.alone(this)
  }

  override fun onListenerDisconnected() {
    said.clear()
    gone()
  }

  override fun onDestroy() {
    gone()
    super.onDestroy()
  }

  private fun gone() {
    if (now === this) now = null
  }

  override fun onNotificationPosted(it: StatusBarNotification, ranking: RankingMap) {
    if (!isOn(this) || !isForOthers(it, ranking)) return
    val extras = it.notification.extras
    val title = extras.getCharSequence(Notification.EXTRA_TITLE).short()
    val text = extras.getCharSequence(Notification.EXTRA_TEXT).short()
    if (title.isEmpty() && text.isEmpty()) return
    val now = (title to text).hashCode()
    if (said.put(it.key, now) == now) return
    val all = JSONObject()
      .put("key", it.key).put("app", nameOf(it.packageName)).put("title", title).put("text", text)
    stayAwake()
    Phone.happened("notified $all")
  }

  override fun onNotificationRemoved(it: StatusBarNotification) {
    said.remove(it.key)
  }

  /** Only what this phone itself would bother a person with now. */
  private fun isForOthers(it: StatusBarNotification, all: RankingMap): Boolean {
    val notice = it.notification
    val kept = Notification.FLAG_ONGOING_EVENT or Notification.FLAG_FOREGROUND_SERVICE or
      Notification.FLAG_GROUP_SUMMARY or Notification.FLAG_LOCAL_ONLY
    if (it.packageName == packageName || it.user != Process.myUserHandle()) return false
    if (notice.flags and kept != 0) return false
    val busy = notice.extras.getInt(Notification.EXTRA_PROGRESS_MAX) > 0 ||
      notice.extras.getBoolean(Notification.EXTRA_PROGRESS_INDETERMINATE)
    if (busy || notice.category == Notification.CATEGORY_TRANSPORT) return false
    if (notice.visibility == Notification.VISIBILITY_SECRET) return false
    val ranking = Ranking()
    // What is not known is not sent.
    if (!all.getRanking(it.key, ranking)) return false
    return ranking.importance >= NotificationManager.IMPORTANCE_DEFAULT &&
      ranking.matchesInterruptionFilter() && !ranking.isSuspended &&
      ranking.lockscreenVisibilityOverride != Notification.VISIBILITY_SECRET
  }

  /** Long enough to send it, while the phone is locked. */
  private fun stayAwake() = awake.acquire(15_000)

  private val awake by lazy {
    getSystemService(PowerManager::class.java)
      .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "punch:mirror").apply { setReferenceCounted(false) }
  }

  private fun nameOf(app: String) = try {
    packageManager.getApplicationLabel(packageManager.getApplicationInfo(app, 0)).short()
  } catch (_: PackageManager.NameNotFoundException) {
    ""
  }

  /** Rust cuts it again, to what may be sent. */
  private fun CharSequence?.short() = this?.take(1000)?.toString().orEmpty()

  companion object {
    private const val ON = "on"

    /** The one that hears about notifications now. Only used on the main thread. */
    private var now: Mirror? = null

    private fun name(context: Context) = ComponentName(context, Mirror::class.java)
    private fun kept(context: Context) = context.getSharedPreferences("mirror", Context.MODE_PRIVATE)

    /** Whether any computer gets them. */
    fun isOn(context: Context) = kept(context).getBoolean(ON, false)

    /** Android keeps the app for it, and would start it again. */
    fun isNeeded(context: Context) = now != null && isOn(context)

    /** Whether a person allowed it in the settings of Android. */
    fun isAllowed(context: Context) = context.getSystemService(NotificationManager::class.java)
      .isNotificationListenerAccessGranted(name(context))

    fun set(context: Context, on: Boolean) {
      if (on != isOn(context)) kept(context).edit().putBoolean(ON, on).commit()
      if (!isAllowed(context)) return
      if (on && now == null) NotificationListenerService.requestRebind(name(context))
      if (!on) now?.requestUnbind()
    }

    /** The one switch for this app in the settings of Android. */
    fun settings(context: Context): Intent =
      Intent(Settings.ACTION_NOTIFICATION_LISTENER_DETAIL_SETTINGS).putExtra(
        Settings.EXTRA_NOTIFICATION_LISTENER_COMPONENT_NAME, name(context).flattenToString()
      )
  }
}
