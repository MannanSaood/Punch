package io.github.mannansaood.punch

import android.app.Activity
import android.graphics.Typeface
import android.os.Build
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.style.ForegroundColorSpan
import android.text.style.StyleSpan
import android.view.MotionEvent
import android.view.View
import android.view.Window
import android.widget.CheckBox
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import androidx.appcompat.app.AlertDialog
import app.tauri.plugin.JSObject
import com.google.android.material.dialog.MaterialAlertDialogBuilder
import org.json.JSONArray
import org.json.JSONObject

/**
 * One question, in the words of `sheet.rs`. It is a dialog of the system and not
 * of the page, so no script can answer it. Closing it in any way means no.
 */
class Question(
  val activity: Activity,
  private val sheet: JSONObject,
  private val answer: (JSObject) -> Unit,
) {
  private val boxes = ArrayList<CheckBox>()
  private var dialog: AlertDialog? = null
  private var open = true

  fun show() {
    if (activity.isFinishing || activity.isDestroyed) return decline()
    val dialog = MaterialAlertDialogBuilder(activity)
      .setView(content())
      .setNegativeButton(sheet.getString("no")) { _, _ -> decline() }
      .setPositiveButton(sheet.getString("yes")) { _, _ -> accept() }
      .setOnCancelListener { decline() }
      .create()
    this.dialog = dialog
    // A tap next to it could be an accident. Back still closes it.
    dialog.setCanceledOnTouchOutside(false)
    dialog.window?.let {
      it.setTitle(sheet.getString("title"))
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) it.setHideOverlayWindows(true)
      else it.callback = Uncovered(it.callback)
    }
    dialog.show()
    // Whoever was about to tap something else must not accept this. So the time
    // starts again whenever this gets in front of something.
    val yes = dialog.getButton(AlertDialog.BUTTON_POSITIVE) ?: return
    val ready = Runnable { yes.isEnabled = true }
    val front = { focused: Boolean ->
      yes.removeCallbacks(ready)
      yes.isEnabled = false
      if (focused) yes.postDelayed(ready, PAUSE)
    }
    front(yes.hasWindowFocus())
    yes.viewTreeObserver.addOnWindowFocusChangeListener { front(it) }
  }

  /**
   * Before Android 12, other apps can cover a part of this, for example the
   * warning. Then no touch counts.
   */
  private class Uncovered(private val own: Window.Callback) : Window.Callback by own {
    override fun dispatchTouchEvent(event: MotionEvent): Boolean {
      val covered =
        MotionEvent.FLAG_WINDOW_IS_OBSCURED or MotionEvent.FLAG_WINDOW_IS_PARTIALLY_OBSCURED
      return event.flags and covered != 0 || own.dispatchTouchEvent(event)
    }
  }

  fun decline() = finish(JSObject().put("yes", false))

  /** Nobody has to answer any more. */
  fun end() = finish(GONE)

  private fun accept() {
    val chosen = JSONArray()
    boxes.forEachIndexed { index, box -> if (box.isChecked) chosen.put(index) }
    finish(JSObject().put("yes", true).put("chosen", chosen))
  }

  private fun finish(said: JSObject) {
    if (!open) return
    open = false
    dialog?.dismiss()
    answer(said)
  }

  private fun content(): View {
    val list = LinearLayout(activity).apply { orientation = LinearLayout.VERTICAL }
    val edge = dp(24)
    list.setPadding(edge, edge, edge, dp(8))
    val title = text(sheet.getString("title"), 20f)
    title.typeface = Typeface.DEFAULT_BOLD
    title.isAccessibilityHeading = true
    // Not a button: whoever is typing must not answer this with a space.
    title.isFocusableInTouchMode = true
    list.addView(title)
    if (!sheet.isNull("warning")) {
      val warning = text(sheet.getString("warning"), 16f)
      warning.setTextColor(activity.getColor(R.color.warn))
      list.addView(warning)
    }
    for (word in strings("words")) {
      list.addView(text(word, 26f).apply { typeface = Typeface.MONOSPACE })
    }
    val choices = sheet.getJSONArray("choices")
    for (index in 0 until choices.length()) {
      val box = choice(choices.getJSONObject(index))
      boxes.add(box)
      list.addView(box)
    }
    for (line in strings("lines")) list.addView(text(line, 16f))
    title.post { title.requestFocus() }
    return ScrollView(activity).apply { addView(list) }
  }

  private fun choice(it: JSONObject): CheckBox {
    val name = it.getString("text")
    val shown = SpannableStringBuilder(name).append("\n").append(it.getString("detail"))
    shown.setSpan(StyleSpan(Typeface.BOLD), 0, name.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
    if (it.getBoolean("careful")) {
      val warn = ForegroundColorSpan(activity.getColor(R.color.warn))
      shown.setSpan(warn, 0, name.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
    }
    return CheckBox(activity).apply {
      text = shown
      textSize = 16f
      isChecked = it.getBoolean("chosen")
      minHeight = dp(48)
      setPadding(dp(8), dp(8), 0, dp(8))
    }
  }

  private fun text(it: String, size: Float) = TextView(activity).apply {
    text = it
    textSize = size
    setTextColor(activity.getColor(R.color.text))
    setPadding(0, 0, 0, dp(12))
  }

  private fun strings(name: String): List<String> {
    val all = sheet.getJSONArray(name)
    return (0 until all.length()).map { all.getString(it) }
  }

  private fun dp(it: Int) = (it * activity.resources.displayMetrics.density).toInt()

  companion object {
    private const val PAUSE = 700L
    val GONE: JSObject get() = JSObject().put("gone", true)
  }
}
