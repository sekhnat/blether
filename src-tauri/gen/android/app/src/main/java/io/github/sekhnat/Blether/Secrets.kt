package io.github.sekhnat.Blether

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Passwords and other secrets: encrypted with an AES-GCM key that never leaves the Android
 * Keystore, stored in the app's private SharedPreferences (excluded from backups).
 */
internal object Secrets {
  private const val KEY_ALIAS = "blether-secrets"
  private const val FILE = "blether-secrets"
  private const val IV_BYTES = 12
  private const val TAG_BITS = 128

  private fun prefs(context: Context) = context.getSharedPreferences(FILE, Context.MODE_PRIVATE)

  private fun key(): SecretKey {
    val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
    (store.getKey(KEY_ALIAS, null) as SecretKey?)?.let { return it }
    val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
    generator.init(
      KeyGenParameterSpec.Builder(KEY_ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
        .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
        .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
        .setKeySize(256)
        .build(),
    )
    return generator.generateKey()
  }

  fun set(context: Context, account: String, value: String) {
    val cipher = Cipher.getInstance("AES/GCM/NoPadding")
    cipher.init(Cipher.ENCRYPT_MODE, key())
    val sealed = cipher.iv + cipher.doFinal(value.toByteArray(Charsets.UTF_8))
    if (!prefs(context).edit().putString(account, Base64.encodeToString(sealed, Base64.NO_WRAP)).commit()) {
      throw IllegalStateException("cannot write $FILE")
    }
  }

  /** The secret, or null if there is none (or it can no longer be decrypted: key reset). */
  fun get(context: Context, account: String): String? {
    val stored = prefs(context).getString(account, null) ?: return null
    return try {
      val sealed = Base64.decode(stored, Base64.NO_WRAP)
      val cipher = Cipher.getInstance("AES/GCM/NoPadding")
      cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(TAG_BITS, sealed, 0, IV_BYTES))
      String(cipher.doFinal(sealed, IV_BYTES, sealed.size - IV_BYTES), Charsets.UTF_8)
    } catch (e: Exception) {
      null
    }
  }

  fun delete(context: Context, account: String) {
    prefs(context).edit().remove(account).commit()
  }
}
