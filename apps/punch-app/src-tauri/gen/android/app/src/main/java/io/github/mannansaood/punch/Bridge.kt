package io.github.mannansaood.punch

import android.app.Activity
import android.app.DownloadManager
import android.content.ClipboardManager
import android.content.Intent
import android.net.ConnectivityManager
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.os.Process
import androidx.activity.result.ActivityResult
import androidx.appcompat.app.AppCompatActivity
import androidx.core.content.IntentCompat
import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.Lifecycle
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
import java.util.concurrent.Executors

/**
 * What only the system can do, for `android.rs`. Pages cannot call any of this:
 * the plugin has no permission entry, so Tauri refuses every page.
 */
@TauriPlugin
class Bridge(first: Activity) : Plugin(first) {
  private val context = first.applicationContext
  private val work = Executors.newCachedThreadPool()
  private val files = Files(context)
  private val vault = Vault(context)
  private val unlock = Unlock()
  private val questions = HashMap<String, Question>()

  /** Questions that ended before they were shown. */
  private val ended = LinkedHashSet<String>()

  /** What other apps shared, until Rust asks for it. */
  private val shared = ArrayDeque<List<Uri>>()
  private var waiting: Invoke? = null

  /** What happened to the app, until Rust asks for it. */
  private val lived = ArrayDeque<String>()
  private var listening: Invoke? = null
  private val notices = Notices(context)

  /** The activity may be another one than at the start. */
  private val activity = { PluginManager.activity ?: first }

  init {
    receive(first.intent)
    Handler(Looper.getMainLooper()).post {
      Keeper.onStop = { happened("stop") }
      ProcessLifecycleOwner.get().lifecycle.addObserver(Visibility())
    }
  }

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
      invoke.reject(error.message ?: error.javaClass.simpleName)
    }
  }

  private fun value(it: Any?) = JSObject().apply { put("value", it ?: JSONObject.NULL) }

  @Command
  fun folders(invoke: Invoke) =
    answer(invoke) { JSObject().apply { put("home", context.noBackupFilesDir.path) } }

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

  private fun open(invoke: Invoke, chosen: List<Uri>) = background(invoke) {
    val opened = JSONArray()
    chosen.take(Files.MOST).forEach { opened.put(files.open(it)) }
    JSObject().apply { put("files", opened) }
  }

  override fun onNewIntent(intent: Intent) = receive(intent)

  private fun receive(intent: Intent?) {
    val uris = try {
      shared(intent)
    } catch (_: RuntimeException) {
      // Another app can put anything in there, also what cannot be read.
      listOf()
    }
    if (uris.isEmpty()) return
    val invoke = waiting
    waiting = null
    if (invoke != null) open(invoke, uris) else shared.addLast(uris)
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
    val uris = shared.removeFirstOrNull()
    if (uris != null) open(invoke, uris) else waiting = invoke
  }

  @Command
  fun deliver(invoke: Invoke) {
    val path = invoke.getArgs().getString("path")
    background(invoke) { files.deliver(path) }
  }

  @Command
  fun showDownloads(invoke: Invoke) =
    answer(invoke) { activity().startActivity(Intent(DownloadManager.ACTION_VIEW_DOWNLOADS)) }

  // ─── Keys ───

  @Command
  fun loadSecret(invoke: Invoke) = background(invoke) { vault.load() }

  @Command
  fun saveSecret(invoke: Invoke) {
    val secret = invoke.getArgs().getString("value")
    background(invoke) { vault.save(secret) }
  }

  @Command
  fun deleteSecret(invoke: Invoke) = background(invoke) { vault.delete() }

  @Command
  fun unlockKey(invoke: Invoke) = background(invoke) { unlock.publicKey(context) }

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
    if (questions[id] === question && !isVisible()) notices.ask(id, notice)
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

  @Command
  fun unaskAll(invoke: Invoke) {
    questions.values.toList().forEach { it.end() }
    invoke.resolve()
  }

  /**
   * A question without its activity cannot be seen, so the answer is no. The page
   * is gone too, also if it was the system that ended the activity.
   */
  override fun onDestroy(activity: AppCompatActivity) {
    questions.values.filter { it.activity === activity }.forEach { it.decline() }
    scan?.takeIf { it.activity === activity }?.close(null)
    if (!activity.isChangingConfigurations) happened("gone")
  }

  // ─── Without the window ───

  private fun isVisible() =
    ProcessLifecycleOwner.get().lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED)

  private inner class Visibility : DefaultLifecycleObserver {
    override fun onStart(owner: LifecycleOwner) {
      questions.keys.forEach { notices.forget(it) }
      happened("visible")
    }

    override fun onStop(owner: LifecycleOwner) {
      questions.forEach { (id, question) -> notices.ask(id, question.notice) }
      happened("hidden")
    }
  }

  private fun happened(what: String) {
    val invoke = listening
    listening = null
    if (invoke != null) invoke.resolve(value(what)) else lived.addLast(what)
  }

  /** Answers as soon as something happens to the app. */
  @Command
  fun life(invoke: Invoke) {
    val what = lived.removeFirstOrNull()
    if (what != null) invoke.resolve(value(what)) else listening = invoke
  }

  @Command
  fun keep(invoke: Invoke) =
    answer(invoke) {
      if (isVisible()) notices.request(activity())
      Keeper.keep(context, notices, invoke.getArgs())
    }

  @Command
  fun rest(invoke: Invoke) = answer(invoke) { Keeper.rest() }

  /**
   * Nothing runs any more. Its window cannot come back in this process, so it
   * ends, and starts again if somebody opened the app in the meantime.
   */
  @Command
  fun leave(invoke: Invoke) {
    invoke.resolve()
    Keeper.rest()
    if (isVisible()) context.startActivity(Notices.restart(context))
    Process.killProcess(Process.myPid())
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
    answer(invoke) {
      val clip = context.getSystemService(ClipboardManager::class.java).primaryClip
      val first = clip?.takeIf { it.itemCount > 0 }?.getItemAt(0)
      value(first?.text?.take(100)?.toString().orEmpty())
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

  @Command
  fun isMetered(invoke: Invoke) =
    answer(invoke) {
      context.getSystemService(ConnectivityManager::class.java).isActiveNetworkMetered
    }
}
