package io.github.mannansaood.punch

import android.accessibilityservice.AccessibilityService
import android.accessibilityservice.GestureDescription
import android.accessibilityservice.GestureDescription.StrokeDescription
import android.graphics.Path
import android.graphics.PointF
import android.os.Build
import android.view.KeyEvent
import android.view.WindowManager
import android.view.accessibility.AccessibilityEvent
import android.view.inputmethod.EditorInfo
import org.json.JSONObject
import java.io.IOException

/**
 * Touches the screen and types for a computer that sees this phone. Android only
 * connects it after a person allowed that in its settings. It asks Android for
 * nothing else: it cannot read what other apps show, and hears nothing about them.
 * Only used on the main thread.
 */
class Fingers : AccessibilityService() {
  override fun onServiceConnected() {
    now = this
  }

  override fun onDestroy() {
    if (now === this) now = null
    super.onDestroy()
  }

  override fun onAccessibilityEvent(event: AccessibilityEvent) = Unit

  override fun onInterrupt() = Unit

  // ─── A finger ───

  /** What lies on the screen now. Android wants the next part to belong to it. */
  private var stroke: StrokeDescription? = null
  private var at = PointF()

  /** Android is still busy with a part. */
  private var moving = false

  /** Where the finger should go, and then whether it leaves. */
  private var next: PointF? = null
  private var leaves = false

  /** What came while the finger before was still leaving, like the second of two fast taps. */
  private val later = ArrayDeque<Pair<String, PointF>>()

  private fun touch(phase: String, x: Double, y: Double) {
    val screen = getSystemService(WindowManager::class.java).maximumWindowMetrics.bounds
    val point = PointF(
      (x * (screen.width() - 1)).toFloat(),
      (y * (screen.height() - 1)).toFloat(),
    )
    if (stroke == null || !leaves) return touch(phase, point)
    if (phase == "move" && later.lastOrNull()?.first == phase) later.removeLast()
    if (later.size >= MOST) later.clear()
    later.addLast(phase to point)
  }

  private fun touch(phase: String, point: PointF) {
    when (phase) {
      "down" -> {
        // Android ends an earlier one by itself.
        stroke = null
        leaves = false
        next = null
        at = point
        play(StrokeDescription(path(point), 0, PART, true))
      }
      "move" -> if (stroke != null && !leaves) {
        next = point
        go()
      }
      else -> if (stroke != null) {
        next = point
        leaves = true
        go()
      }
    }
  }

  private fun go() {
    val before = stroke ?: return
    val point = next ?: return
    if (moving) return
    val path = path(at)
    if (point != at) path.lineTo(point.x, point.y)
    at = point
    next = null
    play(before.continueStroke(path, 0, PART, !leaves))
  }

  private fun path(from: PointF) = Path().apply { moveTo(from.x, from.y) }

  private fun play(part: StrokeDescription) {
    stroke = part
    moving = true
    val done = object : GestureResultCallback() {
      override fun onCompleted(gesture: GestureDescription) = ended(part, true)

      // For example because somebody touches the phone itself.
      override fun onCancelled(gesture: GestureDescription) = ended(part, false)
    }
    val gesture = GestureDescription.Builder().addStroke(part).build()
    if (!dispatchGesture(gesture, done, null)) ended(part, false)
  }

  private fun ended(part: StrokeDescription, well: Boolean) {
    // Another finger came meanwhile.
    if (stroke !== part) return
    moving = false
    if (well && part.willContinue()) return go()
    stroke = null
    leaves = false
    while (later.isNotEmpty() && (stroke == null || !leaves)) {
      val (phase, point) = later.removeFirst()
      touch(phase, point)
    }
  }

  // ─── Keys ───

  private fun key(name: String) {
    val action = when (name) {
      "back" -> GLOBAL_ACTION_BACK
      "home" -> GLOBAL_ACTION_HOME
      "recents" -> GLOBAL_ACTION_RECENTS
      else -> return write(name)
    }
    performGlobalAction(action)
  }

  private fun write(name: String) {
    val code = when (name) {
      "enter" -> KeyEvent.KEYCODE_ENTER
      "backspace" -> KeyEvent.KEYCODE_DEL
      "delete" -> KeyEvent.KEYCODE_FORWARD_DEL
      "left" -> KeyEvent.KEYCODE_DPAD_LEFT
      "right" -> KeyEvent.KEYCODE_DPAD_RIGHT
      "up" -> KeyEvent.KEYCODE_DPAD_UP
      "down" -> KeyEvent.KEYCODE_DPAD_DOWN
      else -> return
    }
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) throw IOException(OLD)
    val field = inputMethod?.currentInputConnection ?: return
    val options = inputMethod?.currentInputEditorInfo?.imeOptions ?: 0
    val action = options and EditorInfo.IME_MASK_ACTION
    val searches = options and EditorInfo.IME_FLAG_NO_ENTER_ACTION == 0 &&
      action != EditorInfo.IME_ACTION_NONE && action != EditorInfo.IME_ACTION_UNSPECIFIED
    // Like the key in the corner of the keyboard, which searches or sends.
    if (code == KeyEvent.KEYCODE_ENTER && searches) return field.performEditorAction(action)
    for (way in listOf(KeyEvent.ACTION_DOWN, KeyEvent.ACTION_UP)) field.sendKeyEvent(KeyEvent(way, code))
  }

  private fun type(text: String) {
    // Before that, nobody but a keyboard may write, without reading all of the
    // screen as well. The keyboard on the screen can be touched.
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) throw IOException(OLD)
    inputMethod?.currentInputConnection?.commitText(text, 1, null)
  }

  companion object {
    /** So long takes one part of a way, in milliseconds. */
    private const val PART = 12L
    private const val MOST = 50
    private const val OLD = "this needs Android 13"

    @Volatile
    private var now: Fingers? = null

    fun isThere() = now != null

    /** Nothing stays on the screen once nobody sees it any more. */
    fun lift() {
      val fingers = now ?: return
      fingers.later.clear()
      if (!fingers.leaves) fingers.touch("up", fingers.at)
    }

    fun act(input: JSONObject) {
      val fingers = now ?: return
      // The phone may be locked already, and the other device knows nothing of it.
      if (!Screen.isShown()) return
      when (input.getString("do")) {
        "touch" -> fingers.touch(
          input.getString("phase"), input.getInt("x") / 65535.0, input.getInt("y") / 65535.0
        )
        "key" -> fingers.key(input.getString("key"))
        "type" -> fingers.type(input.getString("text"))
      }
    }
  }
}
