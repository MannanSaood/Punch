package io.github.mannansaood.punch

import android.net.Uri
import android.webkit.ConsoleMessage
import android.webkit.GeolocationPermissions
import android.webkit.PermissionRequest
import android.webkit.ValueCallback
import android.webkit.WebChromeClient
import android.webkit.WebView

/**
 * What a page may ask of the phone by itself, which is nothing. The one of wry
 * would ask for the camera when a page has a field for a photo, and start an app
 * that records. Punch chooses files with `Bridge.kt` only.
 */
class Chrome(private val own: WebChromeClient) : WebChromeClient() {
  override fun onShowFileChooser(
    page: WebView,
    chosen: ValueCallback<Array<Uri>>,
    params: FileChooserParams,
  ): Boolean {
    chosen.onReceiveValue(null)
    return true
  }

  override fun onPermissionRequest(request: PermissionRequest) = request.deny()

  override fun onGeolocationPermissionsShowPrompt(
    origin: String,
    callback: GeolocationPermissions.Callback,
  ) = callback.invoke(origin, false, false)

  override fun onReceivedTitle(page: WebView, title: String) = own.onReceivedTitle(page, title)

  override fun onConsoleMessage(message: ConsoleMessage) = own.onConsoleMessage(message)
}
