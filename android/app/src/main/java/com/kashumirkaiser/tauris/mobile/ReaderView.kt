package com.kashumirkaiser.tauris.mobile

import android.annotation.SuppressLint
import android.content.Context
import android.net.Uri
import android.view.View
import android.view.ViewGroup
import android.webkit.CookieManager
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebSettings
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.webkit.JavaScriptReplyProxy
import androidx.webkit.WebViewAssetLoader
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import org.json.JSONObject
import java.io.ByteArrayInputStream
import java.util.concurrent.Executor
import java.util.concurrent.RejectedExecutionException

private const val HOST = "appassets.androidplatform.net"
private const val ORIGIN = "https://$HOST"
private const val ENTRY = "$ORIGIN/assets/index.html"

private fun Uri.isReader() = scheme == "https" && authority == HOST

/** The reader may access bundled UI assets and this session's whitelisted pictures.
 * No WebView request, including subframes, is ever forwarded to the desktop. */
private class Assets(context: Context, val session: Session) : WebViewClient() {
    private val assets = WebViewAssetLoader.Builder()
        .addPathHandler("/assets/", WebViewAssetLoader.AssetsPathHandler(context))
        .build()

    override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest) =
        !request.isForMainFrame || request.url.toString().substringBefore('#') != ENTRY

    override fun shouldInterceptRequest(view: WebView, request: WebResourceRequest): WebResourceResponse {
        val url = request.url
        if (request.method == "GET" && url.isReader()) {
            val path = url.path.orEmpty()
            if (path.startsWith("/assets/")) assets.shouldInterceptRequest(url)?.let { return it }
            if (path.startsWith("/images/")) {
                val hash = path.removePrefix("/images/")
                val bytes = runCatching { session.image(hash) }.getOrNull()
                if (bytes != null && bytes.size >= 8) {
                    val type = if (bytes[0] == 0x89.toByte()) "image/png" else "image/jpeg"
                    return WebResourceResponse(type, null, 200, "OK", mapOf(
                        "Cache-Control" to "no-store", "X-Content-Type-Options" to "nosniff"
                    ), ByteArrayInputStream(bytes))
                }
            }
        }
        return WebResourceResponse("text/plain", "UTF-8", 404, "Unavailable", emptyMap(), null)
    }
}

@SuppressLint("SetJavaScriptEnabled")
internal class ReaderView(
    context: Context,
    val session: Session,
    private val reads: Executor,
    private val action: (String) -> Unit
) {
    val web = WebView(context)
    var busy = false
    private var error: String? = null
    private var reply: JavaScriptReplyProxy? = null
    private var started = false
    private var closed = false

    init {
        if (!WebViewFeature.isFeatureSupported(WebViewFeature.WEB_MESSAGE_LISTENER)) {
            throw ReaderError("Update Android System WebView to open Tauris.")
        }
        web.isSaveEnabled = false
        web.importantForAutofill = View.IMPORTANT_FOR_AUTOFILL_NO_EXCLUDE_DESCENDANTS
        web.importantForContentCapture = View.IMPORTANT_FOR_CONTENT_CAPTURE_NO_EXCLUDE_DESCENDANTS
        web.settings.apply {
            javaScriptEnabled = true
            allowFileAccess = false
            allowContentAccess = false
            domStorageEnabled = false
            mixedContentMode = WebSettings.MIXED_CONTENT_NEVER_ALLOW
            cacheMode = WebSettings.LOAD_NO_CACHE
            setSupportZoom(false)
        }
        CookieManager.getInstance().setAcceptCookie(false)
        web.webViewClient = Assets(context.applicationContext, session)
        WebViewCompat.addWebMessageListener(web, "Tauris", setOf(ORIGIN)) { _, message, origin, top, proxy ->
            if (!closed && top && origin.isReader()) {
                reply = proxy
                runCatching { receive(JSONObject(message.data ?: "")) }
            }
        }
        web.loadUrl(ENTRY)
    }

    private fun status() = session.status().put("syncing", busy).put("error", error)

    fun notify(syncing: Boolean, message: String? = null) {
        busy = syncing
        error = message
        if (!closed) reply?.postMessage(JSONObject().put("status", status()).toString())
    }

    private fun receive(msg: JSONObject) {
        val id = msg.getLong("id")
        val op = msg.getString("op")
        val arg = if (msg.isNull("arg")) null else msg.getString("arg")
        fun respond(json: String) {
            if (!closed) reply?.postMessage("{\"id\":$id,\"result\":$json}")
        }
        when (op) {
            "status" -> {
                respond(status().toString())
                if (!started) {
                    started = true
                    if (session.status().getBoolean("paired")) action("auto")
                }
            }
            "pair", "refresh", "forget" -> {
                respond("null")
                action(op)
            }
            else -> {
                try {
                    reads.execute {
                        try {
                            val json = session.read(op, arg)
                            web.post { respond(json) }
                        } catch (e: Exception) {
                            val reason = (e as? ReaderError)?.message ?: "Unable to read this item. Try refreshing."
                            web.post {
                                if (!closed) reply?.postMessage(JSONObject().put("id", id)
                                    .put("error", reason).toString())
                            }
                        }
                    }
                } catch (_: RejectedExecutionException) {
                    // The foreground session just ended.
                }
            }
        }
    }

    fun destroy() {
        closed = true
        reply = null
        (web.parent as? ViewGroup)?.removeView(web)
        web.destroy()
    }
}
