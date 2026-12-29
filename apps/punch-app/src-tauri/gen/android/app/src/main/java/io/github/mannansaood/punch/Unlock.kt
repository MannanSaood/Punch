package io.github.mannansaood.punch

import android.app.Activity
import android.app.KeyguardManager
import android.content.Context
import android.hardware.biometrics.BiometricManager.Authenticators
import android.hardware.biometrics.BiometricPrompt
import android.os.CancellationSignal
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyPermanentlyInvalidatedException
import android.security.keystore.KeyProperties
import android.security.keystore.StrongBoxUnavailableException
import android.util.Base64
import java.io.IOException
import java.security.KeyPairGenerator
import java.security.KeyStore
import java.security.PrivateKey
import java.security.Signature
import java.security.spec.ECGenParameterSpec

/**
 * Proves to a computer that a person is at this device. The key signs one
 * message for each time that somebody unlocks it with a finger, the face or the
 * screen lock. That is checked by the hardware, not by this app.
 */
class Unlock {
  private val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }

  /** The public key, in the form that other systems call SPKI. */
  @Synchronized
  fun publicKey(context: Context): String {
    if (!context.getSystemService(KeyguardManager::class.java).isDeviceSecure) {
      throw IOException("this device has no screen lock")
    }
    try {
      if (store.containsAlias(ALIAS)) signature()
    } catch (_: KeyPermanentlyInvalidatedException) {
      // The screen lock was off in between. Computers that know the old key
      // have to be paired again.
      store.deleteEntry(ALIAS)
    }
    if (!store.containsAlias(ALIAS)) {
      try {
        make(true)
      } catch (_: StrongBoxUnavailableException) {
        make(false)
      }
    }
    return text(store.getCertificate(ALIAS).publicKey.encoded)
  }

  private fun make(strong: Boolean) {
    val spec = KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_SIGN)
      .setAlgorithmParameterSpec(ECGenParameterSpec("secp256r1"))
      .setDigests(KeyProperties.DIGEST_SHA256)
      .setUserAuthenticationRequired(true)
      // 0: once for each signature.
      .setUserAuthenticationParameters(
        0,
        KeyProperties.AUTH_BIOMETRIC_STRONG or KeyProperties.AUTH_DEVICE_CREDENTIAL,
      )
      .setIsStrongBoxBacked(strong)
      .build()
    val maker = KeyPairGenerator.getInstance(KeyProperties.KEY_ALGORITHM_EC, "AndroidKeyStore")
    maker.initialize(spec)
    maker.generateKeyPair()
  }

  private fun signature(): Signature {
    val key = store.getKey(ALIAS, null) as PrivateKey?
      ?: throw IOException("this device was paired without a screen lock")
    return Signature.getInstance("SHA256withECDSA").apply { initSign(key) }
  }

  /** `computer` is shown by the system, where no other app can change it. */
  fun sign(activity: Activity, message: String, computer: String, done: (Result<String>) -> Unit) {
    val signature = try {
      signature()
    } catch (_: KeyPermanentlyInvalidatedException) {
      throw IOException("the screen lock was changed, so this device has to be paired again")
    }
    val prompt = BiometricPrompt.Builder(activity)
      .setTitle("Unlock for $computer")
      .setDescription("This gives you a terminal on $computer.")
      .setAllowedAuthenticators(Authenticators.BIOMETRIC_STRONG or Authenticators.DEVICE_CREDENTIAL)
      .build()
    val callback = object : BiometricPrompt.AuthenticationCallback() {
      override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) {
        done(runCatching {
          signature.update(Base64.decode(message, Base64.NO_WRAP))
          text(signature.sign())
        })
      }

      override fun onAuthenticationError(code: Int, why: CharSequence) {
        done(Result.failure(IOException(why.toString())))
      }
    }
    val secret = BiometricPrompt.CryptoObject(signature)
    prompt.authenticate(secret, CancellationSignal(), activity.mainExecutor, callback)
  }

  private fun text(bytes: ByteArray) = Base64.encodeToString(bytes, Base64.NO_WRAP)

  private companion object {
    const val ALIAS = "punch-unlock"
  }
}
