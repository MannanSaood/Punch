package io.github.mannansaood.punch

import android.app.UiModeManager
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.net.ConnectivityManager
import android.net.Uri
import android.os.BatteryManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.PersistableBundle
import android.os.PowerManager
import android.os.Process
import android.provider.Settings
import android.util.Size
import android.view.HapticFeedbackConstants
import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.ProcessLifecycleOwner
import org.json.JSONException
import org.json.JSONObject
import java.io.IOException
import java.util.concurrent.ExecutionException
import java.util.concurrent.FutureTask

/**
 * What only the system can do, for `phone.rs`, with and without a window. No page
 * can call any of this: only Rust knows it, and Tauri does not. What needs a
 * window is in `Bridge.kt`.
 */
object Phone {
  private lateinit var context: Context
  private val main = Handler(Looper.getMainLooper())
  private val files by lazy { Files(context) }
  private val vault by lazy { Vault(context) }
  private val unlock by lazy { Unlock() }
  private val notices by lazy { Notices(context) }

  /** The window, if there is one. */
  private var activity: MainActivity? = null

  init {
    System.loadLibrary("punch_gui")
  }

  // ─── To Rust ───

  /** Before anything else, and again before each activity starts. */
  @JvmStatic
  private external fun begin(context: Context, alone: Boolean)

  /** Rust hears about it once it runs. */
  @JvmStatic
  external fun happened(what: String)

  /** A notification of another app, for `Mirror`. */
  external fun notified(what: String)

  /** One picture of the screen, or nothing after the last one. It can wait for the network. */
  external fun pictured(data: ByteArray?, whole: Boolean, width: Int, height: Int, time: Long)

  /** 20 ms of what the phone plays, as Opus. The time is in microseconds, as that of a picture. */
  external fun sounded(data: ByteArray, time: Long)

  /** On the main thread, right before Tauri hears about the activity. */
  fun opened(by: MainActivity) {
    prepare(by)
    activity = by
    begin(context, false)
  }

  /** The window is gone, and not only turned to its side. */
  fun closed(by: MainActivity) {
    if (activity !== by) return
    activity = null
    Ringer.stop(context)
    happened("gone")
  }

  /** Rust starts without a window, unless it runs already. */
  fun alone(by: Context) {
    prepare(by)
    begin(context, true)
  }

  private fun prepare(by: Context) {
    if (::context.isInitialized) return
    context = by.applicationContext
    files.forget()
    Ringer.quiet(context)
    ProcessLifecycleOwner.get().lifecycle.addObserver(object : DefaultLifecycleObserver {
      override fun onStart(owner: LifecycleOwner) {
        // Whoever opens it has found the phone.
        Ringer.stop(context)
        happened("visible")
      }

      override fun onStop(owner: LifecycleOwner) = happened("hidden")
    })
  }

  /** Something with a remote control, and without a touchscreen. */
  fun isTelevision(context: Context): Boolean {
    val mode = context.getSystemService(UiModeManager::class.java).currentModeType
    return mode == Configuration.UI_MODE_TYPE_TELEVISION ||
      context.packageManager.hasSystemFeature(PackageManager.FEATURE_LEANBACK)
  }

  fun isVisible() =
    ProcessLifecycleOwner.get().lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED)

  /** Android plays nothing if the person turned this off for the whole phone. */
  private fun feel(what: String) {
    val fine = Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE
    val kind = when (what) {
      "soft" -> HapticFeedbackConstants.KEYBOARD_TAP
      "press" -> HapticFeedbackConstants.VIRTUAL_KEY
      "release" -> HapticFeedbackConstants.VIRTUAL_KEY_RELEASE
      "hold" -> if (fine) HapticFeedbackConstants.DRAG_START else HapticFeedbackConstants.LONG_PRESS
      "tick" -> if (fine) HapticFeedbackConstants.SEGMENT_FREQUENT_TICK else HapticFeedbackConstants.CLOCK_TICK
      "done" -> HapticFeedbackConstants.CONFIRM
      "wrong" -> HapticFeedbackConstants.REJECT
      else -> return
    }
    activity?.window?.decorView?.performHapticFeedback(kind)
  }

  // ─── From Rust ───

  /** Rust calls this from any thread but the main one. */
  @JvmStatic
  fun call(what: String, with: String): String {
    val said = JSONObject()
    try {
      val args = try {
        if (with == "null") JSONObject() else JSONObject(with)
      } catch (_: JSONException) {
        // Its own message repeats all of it, and that can be a secret.
        throw IOException("this cannot be read")
      }
      val value = answer(what, args)
      said.put("value", if (value == null || value is Unit) JSONObject.NULL else value)
    } catch (error: Exception) {
      said.put("error", error.message ?: error.javaClass.simpleName)
    }
    return said.toString()
  }

  private fun answer(what: String, args: JSONObject): Any? = when (what) {
    "kind" -> JSONObject()
      .put("television", isTelevision(context))
      .put("full", BuildConfig.FULL)
      .put("name", Settings.Global.getString(context.contentResolver, Settings.Global.DEVICE_NAME) ?: Build.MODEL)
    "folders" -> JSONObject().put("home", context.noBackupFilesDir.path)
    "deliver" -> files.deliver(args.getString("path"))
    "openInside" -> files.openInside(args.getString("tree"), args.getString("id"))
    // From a paired device, after a yes. It could be a password, so Android does
    // not show it, and keyboards should not keep it.
    "putText" -> {
      val clip = ClipData.newPlainText("Punch", args.getString("text"))
      clip.description.extras =
        PersistableBundle().apply { putBoolean("android.content.extra.IS_SENSITIVE", true) }
      try {
        context.getSystemService(ClipboardManager::class.java).setPrimaryClip(clip)
      } catch (_: RuntimeException) {
        // How much fits also depends on what else goes to the system just then.
        throw IOException("Android did not take the text; try a shorter one, or a file")
      }
    }
    // A person said yes to this address, so Punch is in front.
    "openLink" -> onMain {
      val link = Uri.parse(args.getString("link"))
      if (link.scheme != "https" && link.scheme != "http") throw IOException("this is not a link")
      val intent = Intent(Intent.ACTION_VIEW, link).addCategory(Intent.CATEGORY_BROWSABLE)
      activity?.startActivity(intent) ?: throw IllegalStateException("there is no window")
    }
    "ring" -> onMain { Ringer.start(context, notices, args.getString("name")) }
    "battery" -> context.getSystemService(BatteryManager::class.java).let {
      JSONObject()
        .put("percent", it.getIntProperty(BatteryManager.BATTERY_PROPERTY_CAPACITY).coerceIn(0, 100))
        .put("charging", it.isCharging)
    }
    "loadSecret" -> vault.load()
    "saveSecret" -> vault.save(args.getString("value"))
    "deleteSecret" -> vault.delete()
    "unlockKey" -> unlock.publicKey(context)
    "isMetered" ->
      context.getSystemService(ConnectivityManager::class.java).isActiveNetworkMetered
    // Questions that no window shows yet
    "notice" -> notices.ask(args.getString("id"), args.getJSONObject("notice"))
    "forget" -> notices.forget(args.getString("id"))
    "forgetAll" -> notices.forgetAll()
    "arrived" -> notices.arrived(args)
    "isArrivedShown" -> notices.isArrivedShown()
    // Going on without the window
    "keep" -> onMain {
      activity?.let { if (isVisible()) notices.request(it) }
      Keeper.keep(context, notices, args)
    }
    // Rust may have decided this right before somebody used the switch or the
    // tile. It hears about that next.
    "wait" -> onMain {
      activity?.let { if (isVisible()) notices.request(it) }
      if (Reach.isOn(context)) Keeper.wait(context, notices, args.getBoolean("online"))
    }
    "rest" -> onMain {
      if (Reach.isOn(context)) Keeper.wait(context, notices, false) else Keeper.rest()
    }
    "leave" -> onMain { leave(args.getBoolean("broken")) }
    // Staying reachable
    "reach" -> Reach.isOn(context)
    "setReach" -> onMain { Reach.set(context, args.getBoolean("on")) }
    "limited" -> !context.getSystemService(PowerManager::class.java)
      .isIgnoringBatteryOptimizations(context.packageName)
    "openBattery" -> onMain {
      val list = Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS)
      activity?.startActivity(list) ?: throw IllegalStateException("there is no window")
    }
    // Notifications for a computer
    "isMirrorNeeded" -> onMain { Mirror.isNeeded(context) }
    "setMirror" -> onMain { Mirror.set(context, args.getBoolean("on")) }
    "stayAwake" -> Mirror.stayAwake(context, args.getLong("millis"))
    "mayMirror" -> Mirror.isAllowed(context)
    "feel" -> onMain { feel(args.getString("what")) }
    // This phone on a computer
    "screenStart" -> Screen.wait(
      onMain {
        val size = Size(args.getInt("width"), args.getInt("height"))
        Screen.ask(activity ?: throw IllegalStateException("there is no window"), size)
      }
    )
    "screenHeard" -> onMain { Screen.isHeard() }
    "screenRoom" -> onMain { Screen.setRoom(Size(args.getInt("width"), args.getInt("height"))) }
    "screenStop" -> onMain { Screen.stop() }
    "screenBits" -> onMain { Screen.setBits(args.getInt("bits")) }
    "screenWhole" -> onMain { Screen.whole() }
    "screenInput" -> onMain { Fingers.act(args) }
    "screenTouches" -> Fingers.isThere()
    "screenTypes" -> Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU
    "openFingers" -> onMain {
      activity?.startActivity(Intent(Settings.ACTION_ACCESSIBILITY_SETTINGS))
        ?: throw IllegalStateException("there is no window")
    }
    "openMirror" -> onMain {
      activity?.startActivity(Mirror.settings(context))
        ?: throw IllegalStateException("there is no window")
    }
    else -> throw IllegalArgumentException("$what is unknown")
  }

  private fun <T> onMain(block: () -> T): T {
    val task = FutureTask(block)
    main.post(task)
    try {
      return task.get()
    } catch (error: ExecutionException) {
      throw error.cause as? Exception ?: error
    }
  }

  /**
   * Nothing runs any more. So the process ends, and starts again if somebody
   * opened the app in the meantime. If somebody wants to stay reachable, also
   * since a moment ago, or a computer gets notifications, it only ends if it is
   * broken, and Android starts the service again.
   */
  private fun leave(broken: Boolean) {
    val reach = Reach.isOn(context)
    if (reach && !broken) return
    if (!reach) Keeper.rest()
    // Android would only start it again, to hear about notifications.
    if (Mirror.isNeeded(context) && !broken) return
    if (isVisible()) context.startActivity(Notices.restart(context))
    Ringer.quiet(context)
    Process.killProcess(Process.myPid())
  }
}
