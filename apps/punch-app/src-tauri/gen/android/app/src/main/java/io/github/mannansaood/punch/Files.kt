package io.github.mannansaood.punch

import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.database.Cursor
import android.net.Uri
import android.os.Environment
import android.os.ParcelFileDescriptor
import android.os.SystemClock
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import android.provider.MediaStore
import android.provider.OpenableColumns
import android.system.Os
import android.system.OsConstants
import app.tauri.plugin.JSObject
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.io.IOException
import java.util.UUID

/**
 * Another app can cut a character in two, and Tauri ends the whole app when it
 * gets half of one.
 */
fun String.whole() = String(toByteArray())

/** Files of other apps to send, and received files for other apps. */
class Files(private val context: Context) {
  private val resolver = context.contentResolver

  /** What was delivered from where, and its name there. */
  private val delivered = HashMap<String, String>()

  /** `{name, fd}`, or `{name, problem}`. Whoever gets the `fd` has to close it. */
  fun open(uri: Uri): JSObject {
    val answer = JSObject().put("name", "This file")
    try {
      // Another app could name a file of this one by its path.
      if (uri.scheme != "content") throw IOException("it was not shared in a safe way")
      answer.put("name", nameOf(uri))
      answer.put("fd", descriptor(uri).detachFd())
    } catch (error: Exception) {
      answer.put("problem", (error.message ?: error.javaClass.simpleName).whole())
    }
    return answer
  }

  private fun nameOf(uri: Uri): String {
    val name = resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use {
      if (it.moveToFirst()) it.getString(0) else null
    }
    val last = (name ?: uri.lastPathSegment).orEmpty().substringAfterLast('/')
    return last.whole().ifBlank { "file" }
  }

  /** Nothing if it is a stream, and not a file. */
  private fun direct(uri: Uri): ParcelFileDescriptor? {
    val opened = try {
      resolver.openFileDescriptor(uri, "r")
    } catch (_: IOException) {
      null // A part of a larger file, for example.
    }
    if (opened == null || OsConstants.S_ISREG(Os.fstat(opened.fileDescriptor).st_mode)) return opened
    opened.close()
    return null
  }

  private fun descriptor(uri: Uri): ParcelFileDescriptor {
    direct(uri)?.let { return it }
    // Sending needs the size, and to read it twice. This one is a stream, so it
    // takes a copy, which is gone as soon as it is closed.
    val copy = File(context.cacheDir, "sending-${UUID.randomUUID()}")
    try {
      val from = resolver.openInputStream(uri) ?: throw IOException("it is not there any more")
      from.use { input -> copy.outputStream().use { input.copyTo(it) } }
      return ParcelFileDescriptor.open(copy, ParcelFileDescriptor.MODE_READ_ONLY)
    } finally {
      copy.delete()
    }
  }

  // ─── Whole folders ───

  /**
   * What is in a folder that somebody chose: `{name, tree, files: [{path, id,
   * size}], empty, left_out}`. Another app can answer this with anything, so
   * Rust checks every path.
   */
  fun list(tree: Uri): JSObject {
    try {
      // Without this, the folder is closed together with the window, also while
      // it is being sent.
      resolver.takePersistableUriPermission(tree, Intent.FLAG_GRANT_READ_URI_PERMISSION)
    } catch (_: SecurityException) {
      // Not every app offers that.
    }
    val files = JSONArray()
    val empty = JSONArray()
    var leftOut = 0
    var seen = 0
    var length = 0
    val until = SystemClock.elapsedRealtime() + LONGEST_WAIT
    val root = DocumentsContract.getTreeDocumentId(tree)
    // A folder could say that it is in itself.
    val known = hashSetOf(root)
    val rest = ArrayDeque(listOf(root to ""))
    while (rest.isNotEmpty()) {
      val (folder, inside) = rest.removeLast()
      var anything = false
      children(DocumentsContract.buildChildDocumentsUriUsingTree(tree, folder), until).use {
        while (it.moveToNext()) {
          val id = it.getString(0)
          val name = it.getString(1)
          length += inside.length + (id?.length ?: 0) + (name?.length ?: 0)
          if (++seen > MOST_INSIDE || length > MOST_TEXT) {
            throw IOException("there is too much in this folder; pack it into an archive first")
          }
          val isFolder = it.getString(2) == Document.MIME_TYPE_DIR
          val isReal = it.getInt(4) and Document.FLAG_VIRTUAL_DOCUMENT == 0
          val isWhole = id == id?.whole() && name == name?.whole()
          if (id == null || name == null || !isWhole || !isReal || !known.add(id)) {
            leftOut++
            continue
          }
          anything = true
          val path = inside + name
          if (isFolder) rest.addLast(id to "$path/")
          else files.put(JSONObject().put("path", path).put("id", id).put("size", it.getLong(3)))
        }
      }
      if (!anything && inside.isNotEmpty()) empty.put(inside.dropLast(1))
    }
    return JSObject().apply {
      put("name", nameOf(DocumentsContract.buildDocumentUriUsingTree(tree, root)))
      put("tree", tree.toString())
      put("files", files)
      put("empty", empty)
      put("left_out", leftOut)
    }
  }

  /** Some apps answer at once with what they have, and load the rest. */
  private fun children(of: Uri, until: Long): Cursor {
    var before: Cursor? = null
    while (true) {
      val all = try {
        resolver.query(of, COLUMNS, null, null, null)
      } finally {
        // Not earlier: some only load while somebody still looks.
        before?.close()
      }
      val about = all?.extras
      if (all == null || about?.getString(DocumentsContract.EXTRA_ERROR) != null) {
        all?.close()
        throw IOException("the folder cannot be read")
      }
      if (about?.getBoolean(DocumentsContract.EXTRA_LOADING) != true) return all
      if (SystemClock.elapsedRealtime() > until) {
        all.close()
        throw IOException("the folder is still loading; try again later")
      }
      before = all
      Thread.sleep(500)
    }
  }

  /**
   * One file of such a folder. Whoever gets it has to close it. It is opened many
   * times, so there are no copies of streams.
   */
  fun openInside(tree: String, id: String): Int {
    val file = direct(DocumentsContract.buildDocumentUriUsingTree(Uri.parse(tree), id))
    return file?.detachFd()
      ?: throw IOException("a file in it is gone or cannot be sent from there; copy the folder to this phone first")
  }

  /** Folders that were chosen before the app started again. */
  fun forget() = resolver.persistedUriPermissions.forEach {
    try {
      resolver.releasePersistableUriPermission(it.uri, Intent.FLAG_GRANT_READ_URI_PERMISSION)
    } catch (_: SecurityException) {
      // It is gone already.
    }
  }

  /** Copies a received folder. It gets its name only when it is complete. */
  private fun deliverFolder(source: File): String {
    @Suppress("DEPRECATION") // Apps may still use this path, and only for what they made.
    val downloads = Environment.getExternalStoragePublicDirectory(Environment.DIRECTORY_DOWNLOADS)
    val place = File(downloads, "Punch")
    // Android may have ended the app while it copied. The name is always another
    // one: what an earlier installation left there cannot be deleted.
    place.listFiles { it -> it.name.startsWith(ARRIVING) }?.forEach { it.deleteRecursively() }
    val work = File(place, "$ARRIVING${UUID.randomUUID()}")
    try {
      if (!work.mkdirs()) throw IOException("Downloads cannot be used")
      val copied = File(work, source.name)
      source.walkTopDown().forEach {
        val target = File(copied, it.toRelativeString(source))
        when {
          it.isDirectory -> if (!target.mkdir()) throw IOException("Downloads is full")
          else -> it.inputStream().use { from ->
            target.outputStream().use { to ->
              from.copyTo(to)
              // Not after each of thousands of small ones.
              if (it.length() >= 1 shl 20) to.fd.sync()
            }
          }
        }
      }
      val names = sequenceOf(source.name) + generateSequence(2) { it + 1 }.map { "${source.name} ($it)" }
      val target = names.map { File(place, it) }.first { !it.exists() }
      if (!copied.renameTo(target)) throw IOException("the folder cannot be moved to Downloads")
      // First another name, which Rust knows. If the app ends now, a half deleted
      // folder must not look like one that has arrived.
      val gone = File(source.parentFile, "${UUID.randomUUID()}.punch_done")
      val rest = if (source.renameTo(gone)) gone else source
      rest.deleteRecursively()
      return target.name
    } finally {
      work.deleteRecursively()
    }
  }

  /**
   * Moves something received to Downloads/Punch, and tells its name there. One
   * after the other: what is left from the last time is delivered at the start,
   * and the same can arrive again just then.
   */
  @Synchronized
  fun deliver(path: String): String {
    val source = File(path).canonicalFile
    val own = context.noBackupFilesDir.canonicalFile
    require(source.startsWith(own)) { "this was not received" }
    if (!source.exists()) return requireNotNull(delivered[source.path]) { "this was not received" }
    val name = if (source.isDirectory) deliverFolder(source) else deliverFile(source)
    delivered[source.path] = name
    return name
  }

  private fun deliverFile(source: File): String {
    val values = ContentValues()
    values.put(MediaStore.MediaColumns.DISPLAY_NAME, source.name)
    values.put(MediaStore.MediaColumns.RELATIVE_PATH, "Download/Punch")
    // Nobody else sees it until it is complete.
    values.put(MediaStore.MediaColumns.IS_PENDING, 1)
    // The system adds a number if there is a file with this name.
    val target = resolver.insert(MediaStore.Downloads.EXTERNAL_CONTENT_URI, values)
      ?: throw IOException("Downloads cannot be used")
    try {
      val output = resolver.openOutputStream(target, "w") ?: throw IOException("Downloads is full")
      output.use { to -> source.inputStream().use { it.copyTo(to) } }
      values.clear()
      values.put(MediaStore.MediaColumns.IS_PENDING, 0)
      resolver.update(target, values, null, null)
    } catch (error: Exception) {
      resolver.delete(target, null, null)
      throw error
    }
    source.delete()
    return nameOf(target)
  }

  companion object {
    /** One more than the core takes, so that it can say so. */
    const val MOST = 201

    /** The core has the exact limits. This is only so that it ends. */
    private const val MOST_INSIDE = 25_000
    private const val MOST_TEXT = 10_000_000

    /** For all that is still loading in one folder, in milliseconds. */
    private const val LONGEST_WAIT = 60_000

    /** Folders on their way to Downloads. */
    private const val ARRIVING = ".arriving-"
    private val COLUMNS = arrayOf(
      Document.COLUMN_DOCUMENT_ID,
      Document.COLUMN_DISPLAY_NAME,
      Document.COLUMN_MIME_TYPE,
      Document.COLUMN_SIZE,
      Document.COLUMN_FLAGS,
    )
  }
}
