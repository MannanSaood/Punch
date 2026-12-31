package io.github.mannansaood.punch

import android.Manifest
import android.app.Dialog
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.graphics.Outline
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.net.Uri
import android.os.Build
import android.provider.Settings
import android.util.Size
import android.view.Gravity
import android.view.HapticFeedbackConstants
import android.view.View
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.view.ViewOutlineProvider
import android.view.WindowManager
import android.widget.Button
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import androidx.camera.core.Camera
import androidx.camera.core.CameraSelector
import androidx.camera.core.CameraState
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.ImageProxy
import androidx.camera.core.Preview
import androidx.camera.core.resolutionselector.ResolutionSelector
import androidx.camera.core.resolutionselector.ResolutionStrategy
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import com.google.zxing.BinaryBitmap
import com.google.zxing.PlanarYUVLuminanceSource
import com.google.zxing.common.HybridBinarizer
import com.google.zxing.qrcode.QRCodeReader
import java.util.concurrent.Executors

/**
 * Reads the QR code of another device. It only saves typing: whoever scanned a
 * code is asked the same questions as somebody who typed it.
 *
 * Not in the page, so that no script ever gets a picture. Every picture is
 * looked at in memory and forgotten. What is not a code of Punch is neither
 * passed on nor opened.
 */
class Scan(val activity: MainActivity, private val done: (String?) -> Unit) {
  private val dialog = Dialog(activity, R.style.Scan)
  private val work = Executors.newSingleThreadExecutor()
  private val view = PreviewView(activity)
  private val plain = activity.resources.getFont(R.font.punch)
  private val bold = Typeface.create(plain, 600, false)
  private val title = text(22f, bold, R.color.text)
  private val note = text(16f, plain, R.color.second)
  private val main = button(R.color.text, R.color.background)
  private var provider: ProcessCameraProvider? = null
  private var camera: Camera? = null
  private var open = true

  /** The camera was asked for, so that coming back does not ask twice. */
  private var started = false

  fun show() {
    dialog.setContentView(content())
    dialog.setOnCancelListener { close(null) }
    dialog.window?.let {
      it.setTitle(activity.getString(R.string.scan))
      it.setLayout(MATCH_PARENT, MATCH_PARENT)
      WindowCompat.setDecorFitsSystemWindows(it, false)
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) it.setHideOverlayWindows(true)
      // The camera may see something private, and Android keeps pictures of apps.
      if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) {
        it.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
      }
    }
    dialog.show()
    if (!start()) explain()
    // Somebody may come back from the settings.
    view.viewTreeObserver.addOnWindowFocusChangeListener { front ->
      if (front && open) start()
    }
  }

  fun close(code: String?) {
    if (!open) return
    open = false
    camera?.cameraInfo?.cameraState?.removeObservers(activity)
    provider?.unbindAll()
    work.shutdown()
    dialog.dismiss()
    done(code)
  }

  // ─── The permission ───

  private fun isAllowed() =
    activity.checkSelfPermission(CAMERA) == PackageManager.PERMISSION_GRANTED

  private fun explain() {
    say(R.string.scan_why, R.string.scan_why_note)
    act(R.string.scan_allow) {
      // Android answers a second request at once, and with nothing.
      main.isEnabled = false
      activity.requestPermissions(arrayOf(CAMERA)) {
        main.isEnabled = true
        when {
          !open || start() -> {}
          // Android asks once more. After that, only its settings help.
          activity.shouldShowRequestPermissionRationale(CAMERA) -> explain()
          else -> denied()
        }
      }
    }
  }

  private fun denied() {
    say(R.string.scan_denied, R.string.scan_denied_note)
    act(R.string.scan_settings) {
      val own = Uri.fromParts("package", activity.packageName, null)
      activity.startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, own))
    }
  }

  // ─── The camera ───

  /** Whether the camera may be used, which is then what this shows. */
  private fun start(): Boolean {
    if (!isAllowed()) return false
    if (started) return true
    started = true
    say(R.string.scan, R.string.scan_how)
    main.visibility = View.GONE
    view.visibility = View.VISIBLE
    val coming = ProcessCameraProvider.getInstance(activity)
    coming.addListener({
      if (open) {
        try {
          look(coming.get())
        } catch (_: Exception) {
          broken()
        }
      }
    }, activity.mainExecutor)
    return true
  }

  private fun look(cameras: ProcessCameraProvider) {
    provider = cameras
    val back = CameraSelector.DEFAULT_BACK_CAMERA
    val which = if (cameras.hasCamera(back)) back else CameraSelector.DEFAULT_FRONT_CAMERA
    val shown = Preview.Builder().build()
    shown.setSurfaceProvider(view.surfaceProvider)
    // Enough to read a code from some distance, and as wide as what is shown.
    val size = ResolutionStrategy(
      Size(1280, 960), ResolutionStrategy.FALLBACK_RULE_CLOSEST_HIGHER_THEN_LOWER
    )
    val read = ImageAnalysis.Builder()
      .setResolutionSelector(ResolutionSelector.Builder().setResolutionStrategy(size).build())
      .build()
    read.setAnalyzer(work, Reader { text -> activity.runOnUiThread { seen(text) } })
    cameras.unbindAll()
    camera = cameras.bindToLifecycle(activity, which, shown, read).also {
      it.cameraInfo.cameraState.observe(activity) { state ->
        // Another app may only have it for a moment.
        if (state.error != null) broken()
        else if (state.type == CameraState.Type.OPEN && view.visibility != View.VISIBLE) {
          view.visibility = View.VISIBLE
          say(R.string.scan, R.string.scan_how)
        }
      }
    }
  }

  private fun broken() {
    if (!open) return
    view.visibility = View.INVISIBLE
    say(R.string.scan_broken, R.string.scan_broken_note)
  }

  private fun seen(text: String) {
    if (!open) return
    // Rust decides whether it really is a code.
    if (CODE.matches(text)) {
      view.performHapticFeedback(HapticFeedbackConstants.CONFIRM)
      return close(text)
    }
    // Not what it says: that is text from a stranger.
    say(R.string.scan, R.string.scan_other)
  }

  /** Finds QR codes in what the camera sees, one picture at a time. */
  private class Reader(private val found: (String) -> Unit) : ImageAnalysis.Analyzer {
    private val reader = QRCodeReader()
    private var pixels = ByteArray(0)

    override fun analyze(image: ImageProxy) {
      val text = image.use { read(it) }
      if (text != null) found(text)
    }

    /** Black and white is enough, which is the first part of the picture. */
    private fun read(image: ImageProxy): String? {
      val bright = image.planes[0]
      val row = bright.rowStride
      if (pixels.size != row * image.height) pixels = ByteArray(row * image.height)
      bright.buffer.run { get(pixels, 0, minOf(remaining(), pixels.size)) }
      val picture =
        PlanarYUVLuminanceSource(pixels, row, image.height, 0, 0, image.width, image.height, false)
      return try {
        reader.decode(BinaryBitmap(HybridBinarizer(picture))).text
      } catch (_: Exception) {
        // Usually there is no code, and a damaged one can cause any of them.
        null
      } finally {
        reader.reset()
      }
    }
  }

  // ─── What it looks like ───

  private fun say(what: Int, more: Int) {
    title.setText(what)
    // A screen reader would read it again for every picture.
    if (note.text != activity.getText(more)) note.setText(more)
  }

  private fun act(name: Int, tapped: () -> Unit) {
    view.visibility = View.GONE
    main.setText(name)
    main.visibility = View.VISIBLE
    main.setOnClickListener { tapped() }
  }

  private fun content(): View {
    view.scaleType = PreviewView.ScaleType.FILL_CENTER
    // The other way draws over the round corners.
    view.implementationMode = PreviewView.ImplementationMode.COMPATIBLE
    view.clipToOutline = true
    view.outlineProvider = object : ViewOutlineProvider() {
      override fun getOutline(view: View, outline: Outline) =
        outline.setRoundRect(0, 0, view.width, view.height, dp(28).toFloat())
    }
    view.setBackgroundColor(activity.getColor(R.color.card))
    title.isAccessibilityHeading = true
    note.accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE
    val type = button(R.color.raised, R.color.text)
    type.setText(R.string.scan_type)
    type.setOnClickListener { close(null) }
    val words = LinearLayout(activity)
    words.orientation = LinearLayout.VERTICAL
    words.gravity = Gravity.CENTER
    words.setPadding(dp(4), dp(20), dp(4), 0)
    for (it in listOf(title, note)) words.addView(it, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT))
    for (it in listOf(main, type)) {
      val size = LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT)
      size.topMargin = dp(10)
      words.addView(it, size)
    }
    // Large text may need more than is there.
    val lower = ScrollView(activity)
    lower.isFillViewport = true
    lower.isScrollbarFadingEnabled = false
    lower.addView(words)
    val all = Halves(activity, view, lower)
    all.setBackgroundColor(activity.getColor(R.color.background))
    ViewCompat.setOnApplyWindowInsetsListener(all) { it, insets ->
      val taken = insets.getInsets(
        WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout()
      )
      val space = dp(16)
      it.setPadding(
        taken.left + space, taken.top + space, taken.right + space, taken.bottom + space
      )
      WindowInsetsCompat.CONSUMED
    }
    return all
  }

  /** The picture and the words: one above the other, or side by side. */
  private class Halves(context: Context, private val picture: View, private val words: View) :
    LinearLayout(context) {
    init {
      addView(picture)
      addView(words)
      arrange(resources.configuration)
    }

    override fun onConfigurationChanged(new: Configuration) {
      super.onConfigurationChanged(new)
      arrange(new)
    }

    private fun arrange(now: Configuration) {
      val wide = now.orientation == Configuration.ORIENTATION_LANDSCAPE
      orientation = if (wide) HORIZONTAL else VERTICAL
      gravity = Gravity.CENTER
      val half = { share: Float ->
        if (wide) LinearLayout.LayoutParams(0, MATCH_PARENT, 1f)
        else LinearLayout.LayoutParams(MATCH_PARENT, 0, share)
      }
      picture.layoutParams = half(1.7f)
      words.layoutParams = half(1f)
    }
  }

  private fun text(size: Float, font: Typeface, color: Int) = TextView(activity).apply {
    textSize = size
    typeface = font
    gravity = Gravity.CENTER
    setTextColor(activity.getColor(color))
    setPadding(0, 0, 0, dp(8))
  }

  private fun button(color: Int, words: Int) = Button(activity).apply {
    textSize = 16f
    isAllCaps = false
    typeface = bold
    stateListAnimator = null
    minHeight = dp(56)
    minimumHeight = dp(56)
    background = GradientDrawable().apply {
      setColor(activity.getColor(color))
      cornerRadius = dp(28).toFloat()
    }
    setTextColor(activity.getColor(words))
  }

  private fun dp(it: Int) = (it * activity.resources.displayMetrics.density).toInt()

  companion object {
    private const val CAMERA = Manifest.permission.CAMERA

    /** What a QR code of Punch says, and nothing else. */
    private val CODE = Regex("PUNCH:[0-9]{4}-[0-9A-Z]{3}-[0-9A-Z]{3}")
  }
}
