package com.kashumirkaiser.tauris.mobile

import android.content.Context
import android.util.AtomicFile
import org.json.JSONObject
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.InputStream
import java.security.MessageDigest
import javax.crypto.Cipher
import javax.crypto.spec.GCMParameterSpec
import javax.crypto.spec.SecretKeySpec

private const val MIB = 1024 * 1024
private val itemId = Regex("[a-zA-Z0-9_-]{1,128}")

internal fun InputStream.limitedBytes(limit: Int): ByteArray {
    val out = ByteArrayOutputStream()
    val buffer = ByteArray(16384)
    while (true) {
        val n = read(buffer)
        if (n < 0) return out.toByteArray()
        if (n > limit - out.size()) throw ReaderError("This item is too large to open on this phone.")
        out.write(buffer, 0, n)
    }
}

private data class Snapshot(
    val manifest: JSONObject,
    val lastSync: Long,
    val files: Map<String, String>
) {
    companion object {
        fun parse(manifest: JSONObject, time: Long): Snapshot {
            require(manifest.getInt("v") == 1)
            require(manifest.getString("workspace_id").isNotEmpty())
            require(manifest.getString("workspace_epoch").isNotEmpty())
            val files = mutableMapOf("deadlines" to manifest.getString("deadlines"))
            for (kind in listOf("documents", "sheets")) {
                val entries = manifest.getJSONArray(kind)
                for (i in 0 until entries.length()) {
                    val item = entries.getJSONObject(i)
                    val id = item.getString("id")
                    require(itemId.matches(id) && item.has("title"))
                    require(files.put("$kind/$id", item.getString("hash")) == null)
                }
            }
            val images = manifest.getJSONArray("images")
            for (i in 0 until images.length()) {
                val hash = images.getString(i)
                files["images/$hash"] = hash
            }
            require(files.values.all { hashPattern.matches(it) })
            return Snapshot(manifest, time, files)
        }
    }
}

/** Encrypted content-addressed files. Only a successful, atomic index replacement
 * makes new data visible, even if Android terminates the process during a transfer.
 * One worker handles refreshes. The WebView can keep reading the previous snapshot. */
internal class Session(
    private val context: Context,
    private val directory: File,
    private val key: ByteArray
) : AutoCloseable {
    private val blobs = File(directory, "data")
    @Volatile private var closed = false
    @Volatile private var network: PhoneConnection? = null
    @Volatile private var snapshot: Snapshot? = null
    @Volatile private var account: JSONObject? = null

    init {
        require(key.size == 32)
        if (File(directory, "account").exists()) {
            account = JSONObject(loadText("account"))
            if (File(directory, "index").exists()) {
                snapshot = runCatching {
                    val index = JSONObject(loadText("index"))
                    Snapshot.parse(index.getJSONObject("manifest"), index.getLong("lastSync"))
                }.getOrNull() // Keep the pairing intact. The next sync rebuilds a damaged index.
            }
        }
    }

    private fun file(name: String) = AtomicFile(File(directory, name))

    @Synchronized private fun cipher(): Cipher {
        check(!closed)
        return Cipher.getInstance("AES/GCM/NoPadding")
    }

    @Synchronized private fun load(name: String): ByteArray {
        check(!closed)
        val stored = file(name)
        try {
            val bytes = stored.readFully()
            check(bytes.size >= 28)
            val cipher = cipher()
            cipher.init(Cipher.DECRYPT_MODE, SecretKeySpec(key, "AES"), GCMParameterSpec(128, bytes, 0, 12))
            cipher.updateAAD(name.toByteArray())
            return cipher.doFinal(bytes, 12, bytes.size - 12)
        } catch (e: Exception) {
            // Authentication covers both file contents and their digest-derived
            // names. Evict unreadable blobs so the next refresh repairs them.
            if (name.startsWith("data/") || name == "preferences") stored.delete()
            throw e
        }
    }

    private fun loadText(name: String): String = load(name).toString(Charsets.UTF_8)

    private fun write(name: String, source: InputStream, hash: String? = null, limit: Int = 32 * MIB) {
        val cipher = synchronized(this) {
            cipher().apply {
                init(Cipher.ENCRYPT_MODE, SecretKeySpec(key, "AES"))
                updateAAD(name.toByteArray())
            }
        }
        val digest = MessageDigest.getInstance("SHA-256")
        val destination = file(name)
        val out = destination.startWrite()
        try {
            out.write(cipher.iv)
            val bytes = ByteArray(32768)
            var count = 0
            while (!closed) {
                val n = source.read(bytes)
                if (n < 0) break
                count += n
                if (count > limit) throw ReaderError("A file exceeds the phone size limit.")
                digest.update(bytes, 0, n)
                cipher.update(bytes, 0, n)?.let { out.write(it) }
            }
            check(!closed)
            if (hash != null && hash != digest.digest().hex()) {
                throw ReaderError("A file changed during sync. Refresh to try again.")
            }
            out.write(cipher.doFinal())
            out.fd.sync()
            destination.finishWrite(out)
            check(destination.baseFile.length() == count + 28L)
        } catch (e: Exception) {
            destination.failWrite(out)
            throw e
        }
    }

    private fun store(name: String, value: String) {
        ByteArrayInputStream(value.toByteArray()).use { write(name, it) }
        // AtomicFile.finishWrite logs some I/O errors without throwing. Verify
        // the active index before deleting a single old file.
        check(loadText(name) == value)
    }

    fun status(): JSONObject = JSONObject().apply {
        val visible = snapshot
        put("paired", account != null)
        put("syncing", network != null)
        put("lastSync", visible?.lastSync ?: 0L)
        if (visible != null) put("manifest", visible.manifest)
    }

    @Synchronized fun read(op: String, arg: String?): String {
        check(!closed)
        val path = when (op) {
            "preferences" -> {
                if (arg != null) {
                    require(arg.toByteArray().size <= 65536)
                    store("preferences", arg)
                    return "null"
                }
                if (!File(directory, "preferences").exists()) return "null"
                return JSONObject.quote(loadText("preferences"))
            }
            "deadlines" -> "deadlines"
            "document", "sheet" -> op + "s/" + requireNotNull(arg)
            else -> throw ReaderError("Unknown request.")
        }
        val hash = snapshot?.files?.get(path) ?: throw ReaderError("This item is no longer available.")
        return loadText("data/$hash")
    }

    @Synchronized fun image(hash: String): ByteArray? {
        if (closed || snapshot?.files?.get("images/$hash") != hash) return null
        return load("data/$hash")
    }

    private fun connect(config: JSONObject): PhoneConnection {
        val next = PhoneConnection(context, config)
        synchronized(this) {
            check(!closed && network == null)
            network = next
        }
        return next
    }

    fun pair(qr: String) {
        check(account == null)
        val config = PhoneConnection.parseQr(qr)
        val code = config.remove("code") as String
        val request = connect(config)
        try {
            request.pair(code)
            synchronized(this) {
                check(!closed)
                store("account", config.toString())
                account = config
            }
        } finally {
            network = null
        }
    }

    fun sync() {
        val current = account ?: return
        val config = JSONObject(current.toString())
        val request = connect(config)
        try {
            val next = Snapshot.parse(request.manifest(), System.currentTimeMillis())
            for ((path, hash) in next.files) {
                check(!closed)
                if (File(blobs, hash).isFile) continue
                val maxSize = if (path.startsWith("sheets/")) 16 * MIB else 32 * MIB
                request.get(path) { write("data/$hash", it, hash, maxSize) }
            }
            synchronized(this) {
                check(!closed)
                if (config.toString() != current.toString()) {
                    store("account", config.toString())
                    account = config
                }
                store("index", JSONObject()
                    .put("manifest", next.manifest)
                    .put("lastSync", next.lastSync).toString())
                snapshot = next
            }
            val keep = next.files.values.toSet()
            blobs.listFiles()?.forEach { if (!closed && it.name !in keep) it.delete() }
        } finally {
            network = null
        }
    }

    @Synchronized override fun close() {
        closed = true
        snapshot = null
        account = null
        key.fill(0)
        network?.cancel()
    }
}
