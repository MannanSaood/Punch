package io.github.mannansaood.punch

import android.content.res.Configuration
import android.graphics.Color
import android.os.Build
import android.os.Bundle
import android.view.WindowManager
import android.webkit.WebView
import androidx.activity.OnBackPressedCallback
import androidx.activity.SystemBarStyle
import androidx.activity.enableEdgeToEdge
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat

class MainActivity : TauriActivity() {
  private var page: WebView? = null

  override fun onCreate(savedInstanceState: Bundle?) {
    val dark = SystemBarStyle.dark(Color.TRANSPARENT)
    enableEdgeToEdge(dark, dark)
    hideFromRecents()
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) stayOnBack()
    super.onCreate(savedInstanceState)
    // The page stays clear of the bars, the camera and the keyboard. Older web
    // views do not tell a page where those are.
    ViewCompat.setOnApplyWindowInsetsListener(findViewById(android.R.id.content)) { view, all ->
      val types = WindowInsetsCompat.Type.systemBars() or
        WindowInsetsCompat.Type.displayCutout() or WindowInsetsCompat.Type.ime()
      val edges = all.getInsets(types)
      view.setPadding(edges.left, edges.top, edges.right, edges.bottom)
      WindowInsetsCompat.CONSUMED
    }
  }

  /** The list of recent apps must not show a code. */
  private fun hideFromRecents() {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) setRecentsScreenshotEnabled(false)
    // This also forbids screenshots. Android 11 and 12 have nothing else.
    else window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
  }

  /**
   * Before Android 12, going back from the first screen ended the app and what
   * runs in it. Going back inside the app comes first, because Tauri adds that
   * later.
   */
  private fun stayOnBack() {
    onBackPressedDispatcher.addCallback(object : OnBackPressedCallback(true) {
      override fun handleOnBackPressed() {
        moveTaskToBack(true)
      }
    })
  }

  override fun onWebViewCreate(webView: WebView) {
    super.onWebViewCreate(webView)
    page = webView
  }

  /** A web view asks for the size of text only when it starts. */
  override fun onConfigurationChanged(newConfig: Configuration) {
    super.onConfigurationChanged(newConfig)
    page?.settings?.textZoom = (newConfig.fontScale * 100).toInt()
  }
}
