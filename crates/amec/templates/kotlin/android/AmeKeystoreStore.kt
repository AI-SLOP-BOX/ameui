package ui.ame

import android.content.Context
import android.content.SharedPreferences
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import java.security.KeyStore
import javax.crypto.BadPaddingException
import javax.crypto.Cipher
import javax.crypto.IllegalBlockSizeException
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Reference Android Keystore SecureStore bridge for AmeUI (#2610).
 *
 * Uses a non-exportable `AES/GCM/NoPadding` master key in `AndroidKeyStore`
 * and stores ciphertext in private `SharedPreferences`. This mirrors the iOS
 * Keychain backend (#2585) and avoids the deprecated Jetpack Security
 * `EncryptedSharedPreferences` dependency; migrating from it is a matter of
 * decrypting existing entries once and re-writing them here.
 *
 * Rust (`src/platform/secure_store.rs`) calls the static methods below with
 * validated keys/values. Secrets are never logged or included in exceptions.
 */
object AmeKeystoreStore {
    private const val KEYSTORE = "AndroidKeyStore"
    private const val KEY_ALIAS = "ame_secure_store_master_key"
    private const val PREFS = "ame_secure_store"
    private const val TRANSFORMATION = "AES/GCM/NoPadding"
    private const val GCM_TAG_BITS = 128
    private const val ERROR_PREFIX = "error:"
    private const val READ_FAILED = ERROR_PREFIX + "secure_store read failed"
    private const val CORRUPTED = ERROR_PREFIX + "secure_store payload is corrupted"

    @Volatile
    private var contextRef: Context? = null

    fun attach(context: Context) {
        contextRef = context.applicationContext
    }

    private fun prefs(): SharedPreferences =
        contextRef?.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            ?: error("secure_store is not attached")

    @Synchronized
    private fun masterKey(): SecretKey {
        val keystore = KeyStore.getInstance(KEYSTORE).apply { load(null) }
        (keystore.getKey(KEY_ALIAS, null) as? SecretKey)?.let { return it }
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE)
        generator.init(
            KeyGenParameterSpec.Builder(
                KEY_ALIAS,
                KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT
            )
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .build()
        )
        return generator.generateKey()
    }

    /**
     * Returns the decrypted value, an empty string when the key is absent, or
     * an `error:`-prefixed message when storage or decryption fails.
     */
    @JvmStatic
    fun get(key: String, _unused: String): String {
        return try {
            val stored = prefs().getString(key, null) ?: return ""
            val payload = try {
                Base64.decode(stored, Base64.NO_WRAP)
            } catch (_: IllegalArgumentException) {
                discard(key)
                return CORRUPTED
            }
            if (payload.size < 13) {
                discard(key)
                return CORRUPTED
            }
            val iv = payload.copyOfRange(0, 12)
            val ciphertext = payload.copyOfRange(12, payload.size)
            val cipher = Cipher.getInstance(TRANSFORMATION)
            cipher.init(Cipher.DECRYPT_MODE, masterKey(), GCMParameterSpec(GCM_TAG_BITS, iv))
            try {
                String(cipher.doFinal(ciphertext), Charsets.UTF_8)
            } catch (_: BadPaddingException) {
                discard(key)
                CORRUPTED
            } catch (_: IllegalBlockSizeException) {
                discard(key)
                CORRUPTED
            }
        } catch (_: Throwable) {
            READ_FAILED
        }
    }

    private fun discard(key: String) {
        try {
            prefs().edit().remove(key).commit()
        } catch (_: Throwable) {
            // Storage is unavailable (for example, not attached); nothing to clean up.
        }
    }

    /** Encrypts and stores [value]; returns an empty string on success. */
    @JvmStatic
    fun set(key: String, value: String): String {
        return try {
            val cipher = Cipher.getInstance(TRANSFORMATION)
            cipher.init(Cipher.ENCRYPT_MODE, masterKey())
            val ciphertext = cipher.doFinal(value.toByteArray(Charsets.UTF_8))
            val payload = cipher.iv + ciphertext
            val committed = prefs().edit()
                .putString(key, Base64.encodeToString(payload, Base64.NO_WRAP))
                .commit()
            if (committed) "" else "secure_store write failed"
        } catch (_: Throwable) {
            "secure_store write failed"
        }
    }

    /** Deletes [key]; returns an empty string on success. */
    @JvmStatic
    fun delete(key: String): String {
        return try {
            val committed = prefs().edit().remove(key).commit()
            if (committed) "" else "secure_store delete failed"
        } catch (_: Throwable) {
            "secure_store delete failed"
        }
    }
}
