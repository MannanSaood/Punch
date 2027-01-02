package io.github.mannansaood.punch

import android.app.Activity
import android.app.Dialog
import android.content.res.ColorStateList
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.Drawable
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.RippleDrawable
import android.graphics.drawable.StateListDrawable
import android.os.Build
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.style.ForegroundColorSpan
import android.text.style.StyleSpan
import android.view.ContextThemeWrapper
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.view.Window
import android.view.WindowManager
import android.view.accessibility.AccessibilityEvent
import android.widget.Button
import android.widget.CheckBox
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import app.tauri.plugin.JSObject
import com.google.android.material.checkbox.MaterialCheckBox
import org.json.JSONArray
import org.json.JSONObject

/**
 * One question, in the words of `sheet.rs`. It is a dialog of the system and not
 * of the page, so no script can answer it. Closing it in any way means no.
 */
class Question(
  val activity: Activity,
  private val sheet: JSONObject,
  /** For when nobody can see this. */
  val notice: JSONObject,
  private val answer: (JSObject) -> Unit,
) {
  /** One for each choice. Empty if there is only one, which "yes" is about. */
  private val boxes = ArrayList<CheckBox>()
  private var single = false
  private var dialog: Dialog? = null
  private var open = true
  /** Answered with a remote control, from the other side of the room. */
  private val far = Phone.isTelevision(activity)
  private val large = activity.resources.configuration.fontScale >= 1.3f
  // Android has the letters that these do not have.
  private val plain = activity.resources.getFont(R.font.punch)
  private val bold = Typeface.create(plain, 600, false)

  fun show() {
    if (activity.isFinishing || activity.isDestroyed) return decline()
    val yes = button(sheet.getString("yes"), false) { accept() }
    val dialog = Dialog(activity, R.style.Question)
    this.dialog = dialog
    dialog.setContentView(content(yes))
    dialog.setOnCancelListener { decline() }
    // A tap next to it could be an accident. Back still closes it.
    dialog.setCanceledOnTouchOutside(false)
    dialog.window?.let {
      it.setTitle(sheet.getString("title"))
      it.setGravity(if (far) Gravity.CENTER else Gravity.BOTTOM)
      it.setLayout(if (far) dp(600) else MATCH_PARENT, WRAP_CONTENT)
      if (far) it.setBackgroundDrawable(round(activity.getColor(R.color.card)))
      if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) it.setHideOverlayWindows(true)
      else it.callback = Uncovered(it.callback)
      if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) {
        it.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
      }
    }
    dialog.show()
    // Whoever was about to tap something else must not accept this. So the time
    // starts again whenever this gets in front of something.
    val ready = Runnable { enable(yes, true) }
    val front = { focused: Boolean ->
      yes.removeCallbacks(ready)
      enable(yes, false)
      if (focused) yes.postDelayed(ready, PAUSE)
    }
    front(yes.hasWindowFocus())
    yes.viewTreeObserver.addOnWindowFocusChangeListener { front(it) }
  }

  private fun enable(button: Button, on: Boolean) {
    button.isEnabled = on
    button.alpha = if (on) 1f else 0.55f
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
    if (single) chosen.put(0)
    boxes.forEachIndexed { index, box -> if (box.isChecked) chosen.put(index) }
    finish(JSObject().put("yes", true).put("chosen", chosen))
  }

  private fun finish(said: JSObject) {
    if (!open) return
    open = false
    dialog?.dismiss()
    answer(said)
  }

  /**
   * All of it scrolls, with the buttons at the end. Whoever wants to accept has
   * seen the warning and every file.
   */
  private fun content(yes: Button): View {
    val list = LinearLayout(activity).apply { orientation = LinearLayout.VERTICAL }
    list.setPadding(dp(20), dp(24), dp(20), dp(16))
    val title = text(sheet.getString("title"), 21f, bold)
    title.isAccessibilityHeading = true
    // Not a button: whoever is typing must not answer this with a space.
    title.isFocusableInTouchMode = true
    title.defaultFocusHighlightEnabled = false
    list.addView(title)
    if (!sheet.isNull("warning")) {
      val warning = text(sheet.getString("warning"), 16f, bold)
      warning.setTextColor(activity.getColor(R.color.warn))
      list.addView(box(warning, R.color.careful))
    }
    val code = activity.resources.getFont(R.font.punch_code_bold)
    // A TV is wide and not high. There, all of them are in one row.
    val row = if (far) LinearLayout(activity).also { list.addView(it) } else null
    for (word in strings("words")) {
      // Large, but in one piece on every screen.
      val size = if (large) 20f else if (far) 24f else 28f
      val view = text(word, size, code).apply { gravity = Gravity.CENTER }
      if (row == null) list.addView(view)
      else row.addView(view, LinearLayout.LayoutParams(0, WRAP_CONTENT, 1f))
    }
    val choices = sheet.getJSONArray("choices")
    single = choices.length() == 1 && choices.getJSONObject(0).getBoolean("chosen")
    for (index in 0 until choices.length()) {
      val it = choices.getJSONObject(index)
      if (single) {
        list.addView(box(text("", 16f, plain).apply { text = words(it) }, R.color.raised))
      } else {
        val tick = choice(it)
        boxes.add(tick)
        list.addView(box(tick, R.color.raised))
      }
    }
    for (line in strings("lines")) list.addView(text(line, 16f, plain))
    details(list)
    list.addView(buttons(yes))
    title.post { title.requestFocus() }
    return ScrollView(activity).apply {
      isScrollbarFadingEnabled = false
      addView(list)
    }
  }

  /** What only some people need. It opens in its place. */
  private fun details(list: LinearLayout) {
    val lines = strings("details")
    if (lines.isEmpty()) return
    val more = text(lines.joinToString("\n\n"), 14f, plain)
    more.setTextColor(activity.getColor(R.color.second))
    more.visibility = View.GONE
    val open = button(activity.getString(R.string.details), false) {}
    open.background = shape(Color.TRANSPARENT)
    open.setTextColor(activity.getColor(R.color.second))
    open.setOnClickListener {
      more.visibility = View.VISIBLE
      open.visibility = View.GONE
      // Whoever cannot see it goes on reading there.
      more.isFocusable = true
      more.sendAccessibilityEvent(AccessibilityEvent.TYPE_VIEW_FOCUSED)
    }
    list.addView(open, LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT))
    list.addView(more)
  }

  /** On a surface of its own, with a little room below. */
  private fun box(it: View, color: Int): View {
    it.setPadding(dp(16), dp(12), dp(16), dp(12))
    it.background = GradientDrawable().apply {
      setColor(activity.getColor(color))
      cornerRadius = dp(18).toFloat()
    }
    val size = LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT)
    size.bottomMargin = dp(if (color == R.color.careful) 14 else 6)
    it.layoutParams = size
    return it
  }

  private fun buttons(yes: Button): View {
    val careful = sheet.getBoolean("careful")
    val no = button(sheet.getString("no"), careful) { decline() }
    // The one that stands out is the safe one, if there is a reason for care.
    yes.background = shape(activity.getColor(if (careful) R.color.careful else R.color.text))
    yes.setTextColor(activity.getColor(if (careful) R.color.warn else R.color.background))
    // Long words and large text need the whole width, but not that of a TV.
    val long = maxOf(yes.text.length, no.text.length) > 14
    val stacked = !far && (large || long)
    val row = LinearLayout(activity)
    row.orientation = if (stacked) LinearLayout.VERTICAL else LinearLayout.HORIZONTAL
    row.setPadding(0, dp(8), 0, 0)
    for (button in listOf(no, yes)) {
      val size = if (stacked) LinearLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT)
      else LinearLayout.LayoutParams(0, MATCH_PARENT, 1f)
      if (button === yes) if (stacked) size.topMargin = dp(10) else size.marginStart = dp(10)
      row.addView(button, size)
    }
    return row
  }

  private fun button(name: String, filled: Boolean, tapped: () -> Unit) = Button(activity).apply {
    text = name
    textSize = 15f
    isAllCaps = false
    typeface = bold
    stateListAnimator = null
    minHeight = dp(56)
    minimumHeight = dp(56)
    setPadding(dp(12), dp(10), dp(12), dp(10))
    background = shape(activity.getColor(if (filled) R.color.text else R.color.raised))
    setTextColor(activity.getColor(if (filled) R.color.background else R.color.text))
    setOnClickListener { tapped() }
  }

  private fun round(color: Int) = GradientDrawable().apply {
    setColor(color)
    cornerRadius = dp(28).toFloat()
  }

  private fun shape(color: Int): Drawable {
    val touched = ColorStateList.valueOf(activity.getColor(R.color.off))
    val plain = round(color)
    if (!far) return RippleDrawable(touched, plain, round(Color.WHITE))
    // Everybody in the room has to see which one the remote control is on.
    val chosen = round(color).apply { setStroke(dp(3), activity.getColor(R.color.warn)) }
    val both = StateListDrawable().apply {
      addState(intArrayOf(android.R.attr.state_focused), chosen)
      addState(intArrayOf(), plain)
    }
    return RippleDrawable(touched, both, round(Color.WHITE))
  }

  /** What it is, and below it what that means. */
  private fun words(it: JSONObject): CharSequence {
    val name = it.getString("text")
    val shown = SpannableStringBuilder(name).append("\n").append(it.getString("detail"))
    shown.setSpan(StyleSpan(Typeface.BOLD), 0, name.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
    if (it.getBoolean("careful")) {
      val warn = ForegroundColorSpan(activity.getColor(R.color.warn))
      shown.setSpan(warn, 0, name.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
    }
    return shown
  }

  private fun choice(it: JSONObject) =
    MaterialCheckBox(ContextThemeWrapper(activity, R.style.Question)).apply {
      text = words(it)
      textSize = 16f
      typeface = plain
      setTextColor(activity.getColor(R.color.text))
      isChecked = it.getBoolean("chosen")
      minHeight = dp(48)
    }

  private fun text(it: String, size: Float, font: Typeface) = TextView(activity).apply {
    text = it
    textSize = size
    typeface = font
    setTextColor(activity.getColor(R.color.text))
    setPadding(0, 0, 0, dp(14))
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
