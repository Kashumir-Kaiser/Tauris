package com.kashumirkaiser.tauris.mobile

import android.app.Activity
import android.app.KeyguardManager
import android.hardware.biometrics.BiometricManager.Authenticators
import android.hardware.biometrics.BiometricPrompt
import android.os.CancellationSignal
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.AtomicFile
import java.io.File
import java.security.KeyStore
import java.security.SecureRandom
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/** The OS key never leaves Android Keystore. Every foreground session requires
 * one system authentication to unwrap the random key for the private cache. */
internal class Wallet(private val activity: Activity) {
    val directory = File(activity.noBackupFilesDir, "phone")
    private val envelope = AtomicFile(File(directory, "key"))
    private val alias = "tauris.reader.v1"
    private fun keys() = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }

    fun erase() {
        keys().deleteEntry(alias)
        check(directory.deleteRecursively())
    }

    private fun newKey(): SecretKey {
        val generator = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore")
        val spec = KeyGenParameterSpec.Builder(
            alias, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT
        ).setKeySize(256)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
            .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
            .setUserAuthenticationRequired(true)
            .setUserAuthenticationParameters(
                0, KeyProperties.AUTH_BIOMETRIC_STRONG or KeyProperties.AUTH_DEVICE_CREDENTIAL
            ).build()
        generator.init(spec)
        return generator.generateKey()
    }

    fun unlock(cancel: CancellationSignal, failed: (String) -> Unit, ready: (ByteArray) -> Unit) {
        if (activity.getSystemService(KeyguardManager::class.java)?.isDeviceSecure != true) {
            failed("Set up a secure screen lock in Android settings, then unlock Tauris.")
            return
        }
        val error = "Unable to unlock this copy. Retry, or clear this phone and pair again."
        try {
            val wrapped = if (envelope.baseFile.exists()) envelope.readFully() else null
            val cipher = Cipher.getInstance("AES/GCM/NoPadding")
            if (wrapped == null) {
                cipher.init(Cipher.ENCRYPT_MODE, newKey())
            } else {
                val key = keys().getKey(alias, null) as SecretKey
                cipher.init(Cipher.DECRYPT_MODE, key, GCMParameterSpec(128, wrapped, 0, 12))
            }
            val prompt = BiometricPrompt.Builder(activity)
                .setTitle("Unlock Tauris")
                .setSubtitle("Access your offline workspace on this phone")
                .setAllowedAuthenticators(Authenticators.BIOMETRIC_STRONG or Authenticators.DEVICE_CREDENTIAL)
                .build()
            prompt.authenticate(
                BiometricPrompt.CryptoObject(cipher), cancel, activity.mainExecutor,
                object : BiometricPrompt.AuthenticationCallback() {
                    override fun onAuthenticationError(code: Int, message: CharSequence) {
                        if (!cancel.isCanceled) failed(message.toString())
                    }

                    override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) {
                        if (cancel.isCanceled) return
                        try {
                            val authorized = requireNotNull(result.cryptoObject?.cipher)
                            val raw = if (wrapped == null) {
                                val secret = ByteArray(32).also { SecureRandom().nextBytes(it) }
                                val data = authorized.iv + authorized.doFinal(secret)
                                val out = envelope.startWrite()
                                try {
                                    out.write(data)
                                    envelope.finishWrite(out)
                                } catch (e: Exception) {
                                    envelope.failWrite(out)
                                    throw e
                                }
                                secret
                            } else authorized.doFinal(wrapped, 12, wrapped.size - 12)
                            ready(raw)
                        } catch (_: Exception) {
                            failed(error)
                        }
                    }
                }
            )
        } catch (_: Exception) {
            failed(error)
        }
    }
}
