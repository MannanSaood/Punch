package io.github.mannansaood.punch

import android.Manifest
import android.app.Activity
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.content.res.Configuration
import android.hardware.display.DisplayManager
import android.media.projection.MediaProjection
import android.media.projection.MediaProjectionConfig
import android.media.projection.MediaProjectionManager
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.util.Size
import androidx.activity.result.ActivityResult
import androidx.activity.result.contract.ActivityResultContracts.RequestPermission
import androidx.activity.result.contract.ActivityResultContracts.StartActivityForResult
import androidx.core.content.IntentCompat
import java.io.IOException
import java.util.concurrent.CompletableFuture
import java.util.concurrent.ExecutionException

/**
 * Shows the screen of this phone to a computer or on a TV, after the question of Punch and
 * then the one of Android, each time. Android wants a service for it, which has
 * the same notification as everything else that runs. Only used on the main thread.
 */
class Screen : Service() {
  private val main = Handler(Looper.getMainLooper())
  private var projection: MediaProjection? = null
  private var film: Film? = null
  private var sound: Sound? = null
  private var light: PowerManager.WakeLock? = null

  override fun onBind(intent: Intent?) = null

  override fun onStartCommand(intent: Intent?, flags: Int, id: Int): Int {
    val notices = Notices(this)
    val type = ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PROJECTION
    // Android ends an app that does not do this after each start.
    startForeground(Notices.RUNNING, Keeper.notification() ?: notices.nothing(), type)
    val wish = wanted
    val consent = intent?.let { IntentCompat.getParcelableExtra(it, CONSENT, Intent::class.java) }
    if (wish == null || consent == null || projection != null) {
      if (projection == null) end()
      return START_NOT_STICKY
    }
    running = this
    try {
      show(consent)
      wish.complete(Unit)
    } catch (error: Exception) {
      wish.completeExceptionally(IOException(error.message ?: "the screen cannot be shown"))
      end()
    }
    return START_NOT_STICKY
  }

  private fun show(consent: Intent) {
    val manager = getSystemService(MediaProjectionManager::class.java)
    val projection = checkNotNull(manager.getMediaProjection(Activity.RESULT_OK, consent))
    this.projection = projection
    projection.registerCallback(object : MediaProjection.Callback() {
      // The person ended it in the status bar, or Android did.
      override fun onStop() = end()
    }, main)
    film = Film(this, projection, room, ::end)
    if (mayHear(this)) {
      try {
        sound = Sound(projection)
      } catch (_: RuntimeException) {
        // It can still be seen.
      }
    }
    getSystemService(DisplayManager::class.java).registerDisplayListener(turned, main)
    registerReceiver(locked, IntentFilter(Intent.ACTION_SCREEN_OFF))
    // Nobody can look at a dark screen, and an old phone goes on behind its lock.
    @Suppress("DEPRECATION")
    val kind = PowerManager.SCREEN_DIM_WAKE_LOCK or PowerManager.ON_AFTER_RELEASE
    val power = getSystemService(PowerManager::class.java)
    light = power.newWakeLock(kind, "punch:screen").apply { acquire(LONGEST) }
  }

  private val turned = object : DisplayManager.DisplayListener {
    override fun onDisplayAdded(id: Int) = Unit
    override fun onDisplayRemoved(id: Int) = Unit
    override fun onDisplayChanged(id: Int) {
      film?.fit()
    }
  }

  /** The size can be told here later than above. */
  override fun onConfigurationChanged(now: Configuration) {
    super.onConfigurationChanged(now)
    film?.fit()
  }

  private val locked = object : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) = end()
  }

  private fun end() {
    if (running === this) running = null
    val shown = projection
    projection = null
    Fingers.lift()
    if (shown != null) {
      getSystemService(DisplayManager::class.java).unregisterDisplayListener(turned)
      try {
        unregisterReceiver(locked)
      } catch (_: IllegalArgumentException) {
        // It broke before that.
      }
    }
    sound?.end()
    sound = null
    film?.end()
    film = null
    shown?.stop()
    light?.let { if (it.isHeld) it.release() }
    light = null
    // Rust ends everything, whatever the network still waits for.
    Phone.pictured(null, false, 0, 0, 0)
    stopForeground(STOP_FOREGROUND_REMOVE)
    stopSelf()
  }

  override fun onDestroy() {
    if (projection != null) end()
    super.onDestroy()
  }

  companion object {
    private const val CONSENT = "consent"
    private const val LONGEST = 2 * 60 * 60 * 1000L

    private var running: Screen? = null

    /** What the pictures have to fit into. */
    private var room = Size(0, 0)

    /** Somebody waits for it to begin. */
    private var wanted: CompletableFuture<Unit>? = null

    private fun mayHear(context: Context) =
      context.checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED

    /** Opens the questions of Android. The result waits for the person. */
    fun ask(activity: MainActivity, size: Size): CompletableFuture<Unit> {
      val wish = CompletableFuture<Unit>()
      wanted = wish
      room = size
      // Once. After a no, it is shown without sound.
      if (mayHear(activity) || activity.shouldShowRequestPermissionRationale(Manifest.permission.RECORD_AUDIO)) {
        show(activity, wish)
        return wish
      }
      val asking = activity.activityResultRegistry.register("sound", RequestPermission()) {
        if (wanted === wish && !wish.isDone) show(activity, wish)
      }
      wish.whenComplete { _, _ -> Handler(Looper.getMainLooper()).post { asking.unregister() } }
      asking.launch(Manifest.permission.RECORD_AUDIO)
      return wish
    }

    private fun show(activity: MainActivity, wish: CompletableFuture<Unit>) {
      val manager = activity.getSystemService(MediaProjectionManager::class.java)
      // All of the screen, because one app alone could not be used.
      val question = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
        manager.createScreenCaptureIntent(MediaProjectionConfig.createConfigForDefaultDisplay())
      } else {
        manager.createScreenCaptureIntent()
      }
      val asking = activity.activityResultRegistry.register("screen", StartActivityForResult()) {
        answered(activity, wish, it)
      }
      wish.whenComplete { _, _ -> Handler(Looper.getMainLooper()).post { asking.unregister() } }
      asking.launch(question)
    }

    private fun answered(context: Context, wish: CompletableFuture<Unit>, result: ActivityResult) {
      // It was stopped while the question was open.
      if (wanted !== wish || wish.isDone) return
      val consent = result.data
      if (result.resultCode != Activity.RESULT_OK || consent == null) {
        wish.completeExceptionally(IOException("the person said no"))
        return
      }
      context.startForegroundService(Intent(context, Screen::class.java).putExtra(CONSENT, consent))
    }

    fun wait(wish: CompletableFuture<Unit>) {
      try {
        wish.get()
      } catch (error: ExecutionException) {
        throw error.cause as? Exception ?: error
      }
    }

    fun isShown() = running?.projection != null

    fun setBits(bits: Int) = running?.film?.setBits(bits)

    fun whole() = running?.film?.whole()

    /** Whether what apps play goes along. */
    fun isHeard() = running?.sound != null

    fun setRoom(size: Size) = running?.film?.setRoom(size)

    fun stop() {
      wanted?.completeExceptionally(IOException("it was stopped"))
      wanted = null
      running?.end()
    }
  }
}
