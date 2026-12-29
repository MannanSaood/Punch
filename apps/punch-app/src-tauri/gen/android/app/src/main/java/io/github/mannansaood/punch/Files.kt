package io.github.mannansaood.punch

import android.content.ContentValues
import android.content.Context
import android.net.Uri
import android.os.ParcelFileDescriptor
import android.provider.MediaStore
import android.provider.OpenableColumns
import android.system.Os
import android.system.OsConstants
import app.tauri.plugin.JSObject
import java.io.File
import java.io.IOException
import java.util.UUID

/** Files of other apps to send, and received files for other apps. */
class Files(private val context: Context) {
  private val resolver = context.contentResolver

  /** `{name, fd}`, or `{name, problem}`. Whoever gets the `fd` has to close it. */
  fun open(uri: Uri): JSObject {
    val answer = JSObject().put("name", "This file")
    try {
      // Another app could name a file of this one by its path.
      if (uri.scheme != "content") throw IOException("it was not shared in a safe way")
      answer.put("name", nameOf(uri))
      answer.put("fd", descriptor(uri).detachFd())
    } catch (error: Exception) {
      answer.put("problem", error.message ?: error.javaClass.simpleName)
    }
    return answer
  }

  private fun nameOf(uri: Uri): String {
    val name = resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use {
      if (it.moveToFirst()) it.getString(0) else null
    }
    val last = (name ?: uri.lastPathSegment).orEmpty().substringAfterLast('/')
    return last.ifBlank { "file" }
  }

  private fun descriptor(uri: Uri): ParcelFileDescriptor {
    val direct = try {
      resolver.openFileDescriptor(uri, "r")
    } catch (_: IOException) {
      null // A part of a larger file, for example.
    }
    if (direct != null) {
      if (OsConstants.S_ISREG(Os.fstat(direct.fileDescriptor).st_mode)) return direct
      direct.close()
    }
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

  /** Moves a received file to Downloads/Punch, and tells its name there. */
  fun deliver(path: String): String {
    val source = File(path).canonicalFile
    val own = context.noBackupFilesDir.canonicalFile
    require(source.startsWith(own) && source.isFile) { "this is not a received file" }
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
  }
}
