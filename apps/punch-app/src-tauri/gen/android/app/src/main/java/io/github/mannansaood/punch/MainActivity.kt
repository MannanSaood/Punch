package io.github.mannansaood.punch

import android.content.res.Configuration
import android.graphics.Color
import android.graphics.Rect
import android.graphics.RectF
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.view.View
import android.view.ViewGroup
import android.view.WindowManager
import android.webkit.WebView
import androidx.activity.OnBackPressedCallback
import androidx.activity.SystemBarStyle
import androidx.activity.enableEdgeToEdge
import androidx.core.graphics.Insets
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import app.tauri.plugin.JSObject
import org.json.JSONObject

class MainActivity : TauriActivity() {
  private var page: WebView? = null
  private var insets: WindowInsetsCompat? = null

  /** The page draws behind the status bar too, and keeps its content below it. */
  private var toTop = false

  override fun onCreate(savedInstanceState: Bundle?) {
    val dark = SystemBarStyle.dark(Color.TRANSPARENT)
    enableEdgeToEdge(dark, dark)
    hideFromRecents()
    stayOnBack()
    Phone.opened(this)
    super.onCreate(savedInstanceState)
    // What was shared once does not come again with a window that comes back.
    if (savedInstanceState == null) Bridge.now?.opened(intent)
    // The page stays clear of the bars, the camera and the keyboard. Older web
    // views do not tell a page where those are.
    ViewCompat.setOnApplyWindowInsetsListener(findViewById(android.R.id.content)) { view, all ->
      insets = all
      arrange(view)
      WindowInsetsCompat.CONSUMED
    }
  }

  private fun taken() = insets?.getInsets(
    WindowInsetsCompat.Type.systemBars() or
      WindowInsetsCompat.Type.displayCutout() or WindowInsetsCompat.Type.ime()
  ) ?: Insets.NONE

  private fun arrange(view: View) {
    val edges = taken()
    view.setPadding(edges.left, if (toTop) 0 else edges.top, edges.right, edges.bottom)
  }

  /** For the page, so in its own pixels. */
  fun edges(all: Boolean): JSObject {
    toTop = all
    arrange(findViewById(android.R.id.content))
    val scale = resources.displayMetrics.density.toDouble()
    val hole = camera()?.let {
      val size = minOf(it.width(), it.height())
      JSObject().apply {
        put("x", (it.exactCenterX() - taken().left) / scale)
        // Some phones say that it reaches up to the edge.
        put("y", (it.bottom - size / 2.0) / scale)
        put("size", size / scale)
      }
    }
    return JSObject().apply {
      put("top", taken().top / scale)
      put("hole", hole ?: JSONObject.NULL)
    }
  }

  /** What is cut out of the screen at the top. */
  private fun camera(): Rect? {
    val cutout = insets?.toWindowInsets()?.displayCutout ?: return null
    val top = cutout.boundingRectTop
    if (top.isEmpty) return null
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) return top
    // The box around it is often larger than the hole.
    val exact = RectF()
    cutout.cutoutPath?.computeBounds(exact, true)
    val hole = Rect().also { exact.roundOut(it) }
    return hole.takeIf { !it.isEmpty && Rect.intersects(it, top) } ?: top
  }

  /** The list of recent apps must not show a code. */
  private fun hideFromRecents() {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) setRecentsScreenshotEnabled(false)
    // This also forbids screenshots. Android 11 and 12 have nothing else.
    else window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
  }

  /**
   * Going back from the first screen would end the app and what runs in it, also
   * on Android 15. Going back inside the app comes first, because Tauri adds that
   * later.
   */
  private fun stayOnBack() {
    onBackPressedDispatcher.addCallback(object : OnBackPressedCallback(true) {
      override fun handleOnBackPressed() {
        moveTaskToBack(true)
      }
    })
  }

  override fun onDestroy() {
    super.onDestroy()
    // Android also replaces the window alone, for example when a new wallpaper
    // brings new colours. The page in the old one would go on without anybody
    // who sees it.
    page?.let {
      (it.parent as? ViewGroup)?.removeView(it)
      it.destroy()
    }
    page = null
    if (!isChangingConfigurations) Phone.closed(this)
  }

  override fun onWebViewCreate(webView: WebView) {
    super.onWebViewCreate(webView)
    page = webView
    // Otherwise the first key gives it the focus of Android, and then the web
    // view moves on to the first button of the page.
    webView.requestFocus()
    // The one of wry comes right after this.
    Handler(Looper.getMainLooper()).post {
      webView.webChromeClient?.let { webView.webChromeClient = Chrome(it) }
    }
  }

  /** A web view asks for the size of text only when it starts. */
  override fun onConfigurationChanged(newConfig: Configuration) {
    super.onConfigurationChanged(newConfig)
    page?.settings?.textZoom = (newConfig.fontScale * 100).toInt()
  }
}
