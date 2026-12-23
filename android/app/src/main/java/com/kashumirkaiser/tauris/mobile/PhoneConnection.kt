@file:Suppress("DEPRECATION")

package com.kashumirkaiser.tauris.mobile

import android.content.Context
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import android.os.Build
import android.os.SystemClock
import org.json.JSONObject
import java.io.IOException
import java.io.InputStream
import java.net.Inet4Address
import java.net.Proxy
import java.net.URL
import java.security.MessageDigest
import java.security.SecureRandom
import java.security.cert.CertificateException
import java.security.cert.X509Certificate
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import javax.net.ssl.HttpsURLConnection
import javax.net.ssl.SSLContext
import javax.net.ssl.X509TrustManager

internal class ReaderError(message: String) : Exception(message)
internal val hashPattern = Regex("[a-f0-9]{64}")

internal fun ByteArray.hex(): String {
    val digits = "0123456789abcdef"
    return buildString(size * 2) {
        for (b in this@hex) {
            append(digits[(b.toInt() and 255) shr 4])
            append(digits[b.toInt() and 15])
        }
    }
}

private fun privateIp(host: String): Boolean {
    val octets = host.split('.')
    if (octets.size != 4) return false
    val values = octets.map {
        val n = it.toIntOrNull() ?: return false
        if (n !in 0..255 || n.toString() != it) return false
        n
    }
    return values[0] == 10 ||
        (values[0] == 172 && values[1] in 16..31) ||
        (values[0] == 192 && values[1] == 168)
}

private const val TYPE = "_tauris._tcp."

/** Discovery is an address hint only. The QR certificate remains the sole trust anchor. */
private fun discover(context: Context, pin: String): NsdServiceInfo? {
    val manager = requireNotNull(context.getSystemService(NsdManager::class.java))
    val latch = CountDownLatch(1)
    var result: NsdServiceInfo? = null
    val listener = object : NsdManager.DiscoveryListener {
        override fun onDiscoveryStarted(t: String) {}
        override fun onDiscoveryStopped(t: String) {}
        override fun onStopDiscoveryFailed(t: String, code: Int) {}
        override fun onStartDiscoveryFailed(t: String, code: Int) = latch.countDown()
        override fun onServiceLost(info: NsdServiceInfo) {}
        override fun onServiceFound(info: NsdServiceInfo) {
            if (info.serviceName != "Tauris-" + pin.take(12)) return
            manager.resolveService(info, object : NsdManager.ResolveListener {
                override fun onResolveFailed(service: NsdServiceInfo, code: Int) = latch.countDown()
                override fun onServiceResolved(service: NsdServiceInfo) {
                    result = service
                    latch.countDown()
                }
            })
        }
    }
    manager.discoverServices(TYPE, NsdManager.PROTOCOL_DNS_SD, listener)
    try {
        return if (latch.await(4, TimeUnit.SECONDS)) result else null
    } finally {
        runCatching { manager.stopServiceDiscovery(listener) }
    }
}

private class DesktopPin(private val pin: String) : X509TrustManager {
    override fun getAcceptedIssuers() = emptyArray<X509Certificate>()
    override fun checkClientTrusted(chain: Array<X509Certificate>, authType: String) {
        throw CertificateException()
    }

    fun matches(cert: X509Certificate) =
        MessageDigest.getInstance("SHA-256").digest(cert.encoded).hex() == pin

    override fun checkServerTrusted(chain: Array<X509Certificate>, authType: String) {
        val leaf = chain.firstOrNull() ?: throw CertificateException()
        leaf.checkValidity()
        if (!matches(leaf)) throw CertificateException("Unexpected Tauris desktop certificate")
    }
}

/** Credentials are never exposed to the WebView, DNS-SD, redirects, proxies or logs. */
internal class PhoneConnection(
    private val context: Context,
    val account: JSONObject
) {
    private val wifi: Network
    private val pin = account.getString("pin")
    private val token = account.getString("token")
    private val trust = DesktopPin(pin)
    private val tls = SSLContext.getInstance("TLS").apply { init(null, arrayOf(trust), null) }
    @Volatile private var active: HttpsURLConnection? = null
    @Volatile private var closed = false

    init {
        require(hashPattern.matches(pin) && hashPattern.matches(token))
        val cm = requireNotNull(context.getSystemService(ConnectivityManager::class.java))
        wifi = cm.allNetworks.firstOrNull {
            cm.getNetworkCapabilities(it)?.hasTransport(NetworkCapabilities.TRANSPORT_WIFI) == true
        } ?: throw ReaderError("Connect to your PC’s Wi-Fi to refresh.")
    }

    fun cancel() {
        closed = true
        active?.let { http ->
            // Called when the activity is hidden. Do not wait on a socket
            // while Android is pausing the main thread.
            Thread { runCatching { http.disconnect() } }.start()
        }
    }

    private fun request(path: String, pairing: ByteArray? = null, receive: (InputStream) -> Unit = {}): Int {
        val host = account.getString("host")
        val port = account.getInt("port")
        require(privateIp(host) && port in 1..65535)
        val url = URL("https://$host:$port/phone/v1/$path")
        val http = wifi.openConnection(url, Proxy.NO_PROXY) as HttpsURLConnection
        active = http
        try {
            if (closed) throw InterruptedException()
            http.instanceFollowRedirects = false
            http.useCaches = false
            http.connectTimeout = 3000
            http.readTimeout = 30000
            http.sslSocketFactory = tls.socketFactory
            // A new address need not match a self-signed hostname. Match the entire
            // leaf certificate from the QR instead, before the first HTTP request.
            http.setHostnameVerifier { _, session ->
                val leaf = session.peerCertificates.firstOrNull() as? X509Certificate
                leaf != null && trust.matches(leaf)
            }
            if (pairing == null) {
                http.setRequestProperty("Authorization", "Bearer $token")
            } else {
                http.requestMethod = "POST"
                http.doOutput = true
                http.setRequestProperty("Content-Type", "application/json")
                http.setFixedLengthStreamingMode(pairing.size)
                http.outputStream.use { it.write(pairing) }
            }
            val status = http.responseCode
            if (status == 200 && pairing == null) http.inputStream.use(receive)
            return status
        } finally {
            http.disconnect()
            active = null
        }
    }

    fun pair(code: String) {
        require(hashPattern.matches(code))
        val body = JSONObject().put("code", code).put("token", token)
            .put("name", Build.MODEL.trim().ifEmpty { "Android" }.take(80))
            .toString().toByteArray()
        val until = SystemClock.elapsedRealtime() + 120_000
        while (!closed && SystemClock.elapsedRealtime() < until) {
            when (request("pair", body)) {
                200 -> return
                202 -> Thread.sleep(2000)
                else -> throw ReaderError("Pairing was declined or expired. Scan a new code.")
            }
        }
        throw ReaderError("Pairing expired. Scan a new code.")
    }

    fun get(path: String, receive: (InputStream) -> Unit) {
        when (request(path, receive = receive)) {
            200 -> return
            401, 403 -> throw ReaderError("Phone access was revoked. Pair again on your PC.")
            else -> throw ReaderError("PC data changed or is unavailable. Refresh again.")
        }
    }

    fun manifest(): JSONObject {
        fun fetch(): JSONObject {
            var result: JSONObject? = null
            get("manifest") { stream ->
                val bytes = stream.limitedBytes(16 * 1024 * 1024)
                result = JSONObject(bytes.toString(Charsets.UTF_8))
            }
            return checkNotNull(result)
        }
        try {
            return fetch()
        } catch (e: IOException) {
            if (closed) throw e
            val service = discover(context, pin) ?: throw e
            val ip = (service.host as? Inet4Address)?.hostAddress ?: throw e
            if (!privateIp(ip) || service.port !in 1..65535) throw e
            account.put("host", ip).put("port", service.port)
            return fetch()
        }
    }

    companion object {
        fun parseQr(qr: String): JSONObject {
            try {
                require(qr.length <= 1024)
                val data = JSONObject(qr)
                require(data.getInt("v") == 1 && privateIp(data.getString("host")))
                require(data.getInt("port") in 1..65535)
                require(hashPattern.matches(data.getString("pin")) && hashPattern.matches(data.getString("code")))
                val token = ByteArray(32).also { SecureRandom().nextBytes(it) }.hex()
                return JSONObject().put("host", data.getString("host")).put("port", data.getInt("port"))
                    .put("pin", data.getString("pin")).put("token", token).put("code", data.getString("code"))
            } catch (_: Exception) {
                throw ReaderError("Scan the pairing code in Tauris Settings on your PC.")
            }
        }
    }
}
