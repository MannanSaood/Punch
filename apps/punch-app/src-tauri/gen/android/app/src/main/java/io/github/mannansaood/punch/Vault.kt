package io.github.mannansaood.punch

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.AtomicFile
import android.util.Base64
import java.io.File
import java.io.IOException
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Keeps one secret, the key of this device. It is in no backup, and encrypted
 * with a key that cannot leave Android Keystore, so a copy of the file is
 * worth nothing elsewhere.
 */
class Vault(context: Context, private val alias: String = "punch-device") {
  private val file = AtomicFile(File(context.noBackupFilesDir, "$alias.key"))
  private val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }

  @Synchronized
  fun load(): String? {
    if (!file.baseFile.exists()) return null
    // Making a new key here instead would silently lose every paired device.
    val key = store.getKey(alias, null) as SecretKey?
      ?: throw IOException("Android lost the key of this device. Clear the data of this app.")
    val bytes = file.readFully()
    if (bytes.size <= NONCE) throw IOException("the key of this device is damaged")
    val cipher = Cipher.getInstance(CIPHER)
    cipher.init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(128, bytes, 0, NONCE))
    val secret = cipher.doFinal(bytes, NONCE, bytes.size - NONCE)
    return Base64.encodeToString(secret, Base64.NO_WRAP).also { secret.fill(0) }
  }

  @Synchronized
  fun save(text: String) {
    val secret = Base64.decode(text, Base64.NO_WRAP)
    val cipher = Cipher.getInstance(CIPHER)
    cipher.init(Cipher.ENCRYPT_MODE, store.getKey(alias, null) ?: make())
    val sealed = cipher.iv + cipher.doFinal(secret)
    secret.fill(0)
    val output = file.startWrite()
    try {
      output.write(sealed)
      file.finishWrite(output)
    } catch (error: IOException) {
      file.failWrite(output)
      throw error
    }
  }

  @Synchronized
  fun delete() {
    file.delete()
    store.deleteEntry(alias)
  }

  private fun make(): SecretKey {
    val purposes = KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT
    val spec = KeyGenParameterSpec.Builder(alias, purposes)
      .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
      .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
      .setKeySize(256)
      .build()
    val maker = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
    maker.init(spec)
    return maker.generateKey()
  }

  private companion object {
    const val CIPHER = "AES/GCM/NoPadding"
    const val NONCE = 12
  }
}
