package dev.clanman.android.data.repo

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import androidx.core.content.edit
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * Host tokens encrypted with an AES-256-GCM key that never leaves the Android Keystore.
 * Ciphertext (IV + data, base64) sits in private SharedPreferences keyed by host id.
 */
class TokenVault(context: Context) {
    private val prefs = context.getSharedPreferences("clanman_tokens", Context.MODE_PRIVATE)

    fun get(hostId: String): String? {
        val stored = prefs.getString(hostId, null) ?: return null
        return runCatching {
            val raw = Base64.decode(stored, Base64.NO_WRAP)
            val iv = raw.copyOfRange(0, IV_LEN)
            val cipher = Cipher.getInstance(TRANSFORM)
            cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, iv))
            String(cipher.doFinal(raw, IV_LEN, raw.size - IV_LEN), Charsets.UTF_8)
        }.getOrNull()
    }

    fun put(hostId: String, token: String?) {
        if (token.isNullOrBlank()) {
            prefs.edit { remove(hostId) }
            return
        }
        val encrypted = runCatching { encrypt(token) }.getOrElse {
            // Keystore key invalidated (e.g. lockscreen change): rotate alias once and retry.
            resetKey()
            runCatching { encrypt(token) }.getOrNull()
        } ?: return
        prefs.edit { putString(hostId, Base64.encodeToString(encrypted, Base64.NO_WRAP)) }
    }

    private fun encrypt(token: String): ByteArray {
        val cipher = Cipher.getInstance(TRANSFORM)
        cipher.init(Cipher.ENCRYPT_MODE, key())
        return cipher.iv + cipher.doFinal(token.toByteArray(Charsets.UTF_8))
    }

    @Synchronized
    private fun resetKey() {
        runCatching {
            val ks = KeyStore.getInstance(KEYSTORE).apply { load(null) }
            if (ks.containsAlias(ALIAS)) ks.deleteEntry(ALIAS)
        }
    }

    @Synchronized
    private fun key(): SecretKey {
        val ks = KeyStore.getInstance(KEYSTORE).apply { load(null) }
        (ks.getKey(ALIAS, null) as? SecretKey)?.let { return it }
        val gen = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE)
        gen.init(
            KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                .setKeySize(256)
                .build(),
        )
        return gen.generateKey()
    }

    private companion object {
        const val KEYSTORE = "AndroidKeyStore"
        const val ALIAS = "clanman_host_tokens"
        const val TRANSFORM = "AES/GCM/NoPadding"
        const val IV_LEN = 12
    }
}
