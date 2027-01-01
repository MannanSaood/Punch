package io.github.mannansaood.punch

import android.app.Activity
import android.app.DownloadManager
import android.content.ClipboardManager
import android.content.Intent
import android.net.Uri
import android.os.Handler
import android.os.Looper
import androidx.activity.result.ActivityResult
import androidx.appcompat.app.AppCompatActivity
import androidx.core.content.IntentCompat
import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.ProcessLifecycleOwner
import app.tauri.annotation.ActivityCallback
import app.tauri.annotation.Command
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import app.tauri.plugin.PluginManager
import org.json.JSONArray
import org.json.JSONObject
import java.io.IOException
import java.util.concurrent.Executors

/**
 * What only the system can do and needs a window, for `android.rs`. Pages cannot
 * call any of this: the plugin has no permission entry, so Tauri refuses every
 * page. There is one for the whole process, also if a window goes and another
 * one comes.
 */
@TauriPlugin
class Bridge(first: Activity) : Plugin(first) {
  private val context = first.applicationContext
  private val work = Executors.newCachedThreadPool()
  private val files = Files(context)
  private val unlock = Unlock()
  private val questions = HashMap<String, Question>()

  /** Questions that ended before they were shown. */
  private val ended = LinkedHashSet<String>()

  /** What other apps shared, until Rust asks for it. */
  private val shared = ArrayDeque<Shared>()
  private var waiting: Invoke? = null

  private val notices = Notices(context)

  /** The activity may be another one than at the start. */
  private val activity = { PluginManager.activity ?: first }

  init {
    now = this
    receive(first.intent)
    Handler(Looper.getMainLooper()).post {
      ProcessLifecycleOwner.get().lifecycle.addObserver(Visibility())
    }
  }

  /** Another activity than the first one. */
  fun opened(intent: Intent?) = receive(intent)

  /** Runs somewhere else than on the thread of the user interface. */
  private fun background(invoke: Invoke, block: () -> Any?) {
    work.execute { answer(invoke, block) }
  }

  private fun answer(invoke: Invoke, block: () -> Any?) {
    try {
      when (val result = block()) {
        is Unit -> invoke.resolve()
        is JSObject -> invoke.resolve(result)
        else -> invoke.resolve(value(result))
      }
    } catch (error: Exception) {
      invoke.reject((error.message ?: error.javaClass.simpleName).whole())
    }
  }

  private fun value(it: Any?) =
    JSObject().apply { put("value", if (it is String) it.whole() else it ?: JSONObject.NULL) }

  // ─── Files ───

  @Command
  fun chooseFiles(invoke: Invoke) {
    val intent = Intent(Intent.ACTION_OPEN_DOCUMENT)
      .addCategory(Intent.CATEGORY_OPENABLE)
      .setType("*/*")
      .putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true)
    startActivityForResult(invoke, intent, "chosen")
  }

  @ActivityCallback
  fun chosen(invoke: Invoke, result: ActivityResult) {
    val clip = result.data?.clipData
    val chosen = when {
      result.resultCode != Activity.RESULT_OK -> listOf()
      clip != null -> (0 until clip.itemCount).mapNotNull { clip.getItemAt(it).uri }
      else -> listOfNotNull(result.data?.data)
    }
    open(invoke, chosen)
  }

  /** Android does not let anybody choose all of Downloads, or of the storage. */
  @Command
  fun chooseFolder(invoke: Invoke) =
    startActivityForResult(invoke, Intent(Intent.ACTION_OPEN_DOCUMENT_TREE), "folderChosen")

  @ActivityCallback
  fun folderChosen(invoke: Invoke, result: ActivityResult) {
    val tree = result.data?.data.takeIf { result.resultCode == Activity.RESULT_OK }
    background(invoke) { JSObject().apply { put("folder", tree?.let(files::list) ?: JSONObject.NULL) } }
  }

  private fun open(invoke: Invoke, chosen: List<Uri>) = background(invoke) {
    val opened = JSONArray()
    chosen.take(Files.MOST).forEach { opened.put(files.open(it)) }
    JSObject().apply { put("files", opened) }
  }

  override fun onNewIntent(intent: Intent) = receive(intent)

  private fun receive(intent: Intent?) {
    val it = try {
      Shared(shared(intent), text(intent))
    } catch (_: RuntimeException) {
      // Another app can put anything in there, also what cannot be read.
      return
    }
    if (it.uris.isEmpty() && it.text == null) return
    val invoke = waiting
    waiting = null
    if (invoke != null) pass(invoke, it) else shared.addLast(it)
  }

  private class Shared(val uris: List<Uri>, val text: String?)

  private fun pass(invoke: Invoke, it: Shared) {
    // Many apps add a few words to a file. They mean the file.
    if (it.uris.isNotEmpty() || it.text == null) return open(invoke, it.uris)
    answer(invoke) { JSObject().apply { put("files", JSONArray()).put("text", it.text.whole()) } }
  }

  /** A link from a browser, for example. */
  private fun text(intent: Intent?): String? {
    if (intent == null || intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0) return null
    if (intent.action != Intent.ACTION_SEND) return null
    val text = intent.getCharSequenceExtra(Intent.EXTRA_TEXT) ?: return null
    return text.takeIf { it.isNotBlank() }?.take(MOST_TEXT + 1)?.toString()?.trim()
  }

  private fun shared(intent: Intent?): List<Uri> {
    // Opening the app again from the list of recent apps repeats the old one.
    if (intent == null || intent.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0) {
      return listOf()
    }
    val stream = Intent.EXTRA_STREAM
    val uris: List<Any?> = when (intent.action) {
      Intent.ACTION_SEND ->
        listOfNotNull(IntentCompat.getParcelableExtra(intent, stream, Uri::class.java))
      Intent.ACTION_SEND_MULTIPLE ->
        IntentCompat.getParcelableArrayListExtra(intent, stream, Uri::class.java).orEmpty()
      else -> listOf()
    }
    return uris.filterIsInstance<Uri>().take(Files.MOST)
  }

  /** Answers as soon as another app shares something. */
  @Command
  fun shared(invoke: Invoke) {
    val next = shared.removeFirstOrNull()
    if (next != null) pass(invoke, next) else waiting = invoke
  }

  @Command
  fun showDownloads(invoke: Invoke) =
    answer(invoke) { activity().startActivity(Intent(DownloadManager.ACTION_VIEW_DOWNLOADS)) }

  // ─── Unlocking ───

  @Command
  fun unlock(invoke: Invoke) {
    val args = invoke.getArgs()
    try {
      unlock.sign(activity(), args.getString("message"), args.getString("computer")) { result ->
        answer(invoke) { result.getOrThrow() }
      }
    } catch (error: Exception) {
      invoke.reject(error.message ?: "this device could not be unlocked")
    }
  }

  // ─── Questions ───

  @Command
  fun ask(invoke: Invoke) {
    val sheet = invoke.getArgs().getJSONObject("sheet")
    val id = sheet.getString("id")
    if (ended.remove(id)) return invoke.resolve(Question.GONE)
    val notice = invoke.getArgs().getJSONObject("notice")
    val question = Question(activity(), sheet, notice) { answer ->
      questions.remove(id)
      notices.forget(id)
      invoke.resolve(answer)
    }
    questions[id] = question
    question.show()
    if (questions[id] !== question) return
    // It may have been there before the window was.
    if (Phone.isVisible()) notices.forget(id) else notices.ask(id, notice)
  }

  @Command
  fun unask(invoke: Invoke) {
    val id = invoke.getArgs().getString("id")
    val question = questions[id]
    if (question != null) question.end()
    else {
      ended.add(id)
      if (ended.size > 100) ended.remove(ended.first())
    }
    invoke.resolve()
  }

  /**
   * A question without its activity cannot be seen, so the answer is no, also if
   * it was the system that ended the activity.
   */
  override fun onDestroy(activity: AppCompatActivity) {
    questions.values.filter { it.activity === activity }.forEach { it.decline() }
    scan?.takeIf { it.activity === activity }?.close(null)
  }

  // ─── While nobody sees the app ───

  private inner class Visibility : DefaultLifecycleObserver {
    override fun onStart(owner: LifecycleOwner) {
      questions.keys.forEach { notices.forget(it) }
    }

    override fun onStop(owner: LifecycleOwner) {
      questions.forEach { (id, question) -> notices.ask(id, question.notice) }
    }
  }

  // ─── Other ───

  @Command
  fun shareText(invoke: Invoke) {
    val text = invoke.getArgs().getString("value")
    answer(invoke) {
      val intent = Intent(Intent.ACTION_SEND).setType("text/plain")
      activity().startActivity(Intent.createChooser(intent.putExtra(Intent.EXTRA_TEXT, text), null))
    }
  }

  @Command
  fun openAddress(invoke: Invoke) {
    val address = Uri.parse(invoke.getArgs().getString("value"))
    answer(invoke) { activity().startActivity(Intent(Intent.ACTION_VIEW, address)) }
  }

  /** Rust only passes it on if it is a code. */
  @Command
  fun clipboard(invoke: Invoke) =
    answer(invoke) { value(copiedText()?.take(100)?.toString().orEmpty()) }

  /** All of it, for a paired device. The page never gets it. */
  @Command
  fun copied(invoke: Invoke) =
    answer(invoke) {
      val text = copiedText()
      if (text != null && text.length > MOST_TEXT) throw IOException("this text is too long; send it as a file")
      value(text?.toString().orEmpty())
    }

  /** When the text was copied that this looked at last. */
  private var lookedAt = 0L

  /**
   * What was copied in the last minutes, once, for the devices that share the
   * clipboard. Nothing if it is marked as secret, as by password managers, and by
   * Punch for what came from another device. To look at the marks does not count
   * as reading, so Android shows nothing until there is something to send.
   */
  @Command
  fun newlyCopied(invoke: Invoke) =
    answer(invoke) {
      val clipboard = context.getSystemService(ClipboardManager::class.java)
      val about = clipboard.primaryClipDescription
      val age = about?.let { System.currentTimeMillis() - it.timestamp }
      val secret = about?.extras?.getBoolean("android.content.extra.IS_SENSITIVE") ?: false
      if (about == null || age !in 0..NEWLY || about.timestamp <= lookedAt || secret) value(null)
      else {
        lookedAt = about.timestamp
        value(copiedText()?.takeIf { it.length <= MOST_TEXT }?.toString())
      }
    }

  /** What is there now goes nowhere by itself. */
  @Command
  fun forgetCopied(invoke: Invoke) =
    answer(invoke) {
      lookedAt = System.currentTimeMillis()
      value(null)
    }

  /** Only text. What an address stands for would have to be read from its app. */
  private fun copiedText(): CharSequence? {
    val clip = context.getSystemService(ClipboardManager::class.java).primaryClip
    return clip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.text
  }

  private var scan: Scan? = null

  /** What the QR code of another device says, or nothing if the person closed it. */
  @Command
  fun scan(invoke: Invoke) {
    if (scan != null) return invoke.reject("the camera is open already")
    // Nothing may get in front of a question.
    if (questions.isNotEmpty()) return invoke.reject("answer the open question first")
    val main = activity() as MainActivity
    if (main.isFinishing || main.isDestroyed) return invoke.reject("there is no window")
    val opened = Scan(main) { code ->
      scan = null
      invoke.resolve(value(code))
    }
    scan = opened
    try {
      opened.show()
    } catch (_: RuntimeException) {
      opened.close(null)
    }
  }

  /** Says what is at the top of the screen, and whether the page draws there too. */
  @Command
  fun edges(invoke: Invoke) {
    val all = invoke.getArgs().getBoolean("all")
    val main = activity() as MainActivity
    main.runOnUiThread { answer(invoke) { main.edges(all) } }
  }

  companion object {
    /** More than the core takes, so that it can say so. */
    private const val MOST_TEXT = 1 shl 21

    /** In milliseconds. Whoever opens Punch later did not copy it for this. */
    private const val NEWLY = 2 * 60 * 1000L

    /** There is none before the first window. */
    var now: Bridge? = null
      private set
  }
}
