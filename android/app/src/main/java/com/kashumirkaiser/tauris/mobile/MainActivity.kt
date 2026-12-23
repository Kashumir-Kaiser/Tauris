@file:Suppress("DEPRECATION")

package com.kashumirkaiser.tauris.mobile

import android.Manifest
import android.app.Activity
import android.app.AlertDialog
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.graphics.Color
import android.os.Build
import android.os.Bundle
import android.os.CancellationSignal
import android.view.Gravity
import android.view.View
import android.view.WindowInsets
import android.view.WindowInsetsController
import android.view.WindowManager
import android.widget.Button
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView
import android.window.OnBackInvokedDispatcher
import com.google.zxing.BarcodeFormat
import com.journeyapps.barcodescanner.BarcodeCallback
import com.journeyapps.barcodescanner.BarcodeResult
import com.journeyapps.barcodescanner.BarcodeView
import com.journeyapps.barcodescanner.DefaultDecoderFactory
import java.util.concurrent.Executors

class MainActivity : Activity() {
    private val wallet by lazy { Wallet(this) }
    private val worker = Executors.newSingleThreadExecutor()
    private val reads = Executors.newSingleThreadExecutor()
    private lateinit var root: FrameLayout
    private lateinit var message: TextView
    private lateinit var gate: LinearLayout
    private var reader: ReaderView? = null
    private var prompt: CancellationSignal? = null
    private var scanner: BarcodeView? = null
    private var confirming: AlertDialog? = null
    private var permissionAction: String? = null
    private var opening = false
    private var foreground = false
    private var autoUnlock = true

    private val green = Color.rgb(11, 53, 45)
    private val pale = Color.rgb(219, 249, 182)
    private fun dp(px: Int) = (px * resources.displayMetrics.density).toInt()

    override fun onCreate(saved: Bundle?) {
        // Android WebView derives prefers-color-scheme from the activity theme.
        val night = resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK
        setTheme(if (night == Configuration.UI_MODE_NIGHT_YES) android.R.style.Theme_Material_NoActionBar
            else android.R.style.Theme_Material_Light_NoActionBar)
        super.onCreate(saved)
        window.addFlags(WindowManager.LayoutParams.FLAG_SECURE)
        window.setDecorFitsSystemWindows(false)
        window.statusBarColor = green
        window.navigationBarColor = green
        root = FrameLayout(this).apply {
            setBackgroundColor(green)
            setOnApplyWindowInsetsListener { view, insets ->
                val safe = insets.getInsets(
                    WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout() or WindowInsets.Type.ime()
                )
                view.setPadding(safe.left, safe.top, safe.right, safe.bottom)
                WindowInsets.CONSUMED
            }
        }
        gate = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER
            setPadding(dp(28), dp(12), dp(28), dp(12))
            setBackgroundColor(green)
            addView(ImageView(context).apply {
                setImageResource(R.mipmap.ic_launcher)
                contentDescription = "Tauris"
            }, dp(68), dp(68))
            message = TextView(context).apply {
                text = "Tauris is locked"
                gravity = Gravity.CENTER
                setTextColor(Color.WHITE)
                textSize = 17f
                setPadding(0, dp(12), 0, dp(18))
                accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE
            }
            addView(message)
            addView(button("Unlock Tauris") { unlock() })
            addView(button("Clear phone data") { confirmErase() })
        }
        root.addView(gate)
        setContentView(root)
        // PhoneWindow installs its DecorView with the content. Accessing its
        // insets controller earlier can crash on Android 15.
        window.insetsController?.setSystemBarsAppearance(0,
            WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS or
                WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS)
        if (Build.VERSION.SDK_INT >= 33) {
            onBackInvokedDispatcher.registerOnBackInvokedCallback(OnBackInvokedDispatcher.PRIORITY_DEFAULT) {
                navigateBack()
            }
        }
    }

    private fun button(label: String, action: () -> Unit) =
        Button(this, null, android.R.attr.borderlessButtonStyle).apply {
            isAllCaps = false
            text = label
            setTextColor(pale)
            minHeight = dp(48)
            setOnClickListener { action() }
        }

    @Deprecated("Android 12 and earlier")
    override fun onBackPressed() = navigateBack()

    private fun navigateBack() {
        val web = reader?.web
        when {
            scanner != null -> stopScan()
            web != null && web.canGoBack() -> web.goBack()
            else -> finish()
        }
    }

    override fun onResume() {
        super.onResume()
        foreground = true
        if (reader != null) {
            gate.visibility = View.GONE
            reader?.web?.onResume()
            scanner?.resume()
        } else if (autoUnlock && prompt == null) {
            unlock()
        }
    }

    override fun onPause() {
        foreground = false
        gate.bringToFront()
        gate.visibility = View.VISIBLE
        reader?.web?.onPause()
        if (reader != null && permissionAction == null) lock()
        if (opening) {
            opening = false
            prompt?.cancel()
            prompt = null
            autoUnlock = true
        }
        super.onPause()
    }

    override fun onStop() {
        // A device credential prompt can temporarily cover the whole activity.
        // Only destroy an existing unlocked session, never cancel that system UI.
        if (reader != null) lock()
        super.onStop()
    }

    override fun onDestroy() {
        prompt?.cancel()
        lock()
        worker.shutdownNow()
        reads.shutdownNow()
        super.onDestroy()
    }

    private fun lock() {
        confirming?.dismiss()
        stopScan()
        val old = reader
        reader = null
        permissionAction = null
        old?.destroy()
        // Revoke access before the next authentication.
        old?.session?.close()
        message.text = "Tauris is locked"
        gate.visibility = View.VISIBLE
        autoUnlock = true
    }

    private fun unlock() {
        if (!foreground || reader != null || prompt != null) return
        autoUnlock = false
        val signal = CancellationSignal()
        prompt = signal
        wallet.unlock(signal, { reason ->
            prompt = null
            message.text = reason
        }) { key ->
            // Device credential authentication may return just before onResume.
            // Never start a reader while a different app is in the foreground.
            openWhenVisible(signal, key, attempts = 20)
        }
    }

    private fun openWhenVisible(signal: CancellationSignal, key: ByteArray, attempts: Int) {
        if (signal.isCanceled || prompt !== signal) {
            key.fill(0)
            return
        }
        if (!foreground) {
            if (attempts > 0) {
                root.postDelayed({ openWhenVisible(signal, key, attempts - 1) }, 50)
            } else {
                key.fill(0)
                prompt = null
                autoUnlock = true
            }
            return
        }
        opening = true
        reads.execute {
            val result = runCatching { Session(applicationContext, wallet.directory, key) }
            runOnUiThread {
                if (prompt !== signal || signal.isCanceled || isDestroyed || !foreground) {
                    key.fill(0)
                    return@runOnUiThread
                }
                opening = false
                prompt = null
                try {
                    val opened = ReaderView(this, result.getOrThrow(), reads, ::action)
                    reader = opened
                    root.addView(opened.web, 0)
                    gate.visibility = View.GONE
                } catch (e: Exception) {
                    key.fill(0)
                    message.text = (e as? ReaderError)?.message
                        ?: "Cannot open this copy. Clear phone data and pair again."
                }
            }
        }
    }

    private fun confirmErase() {
        if (prompt != null || confirming != null) return
        confirming = AlertDialog.Builder(this)
            .setTitle("Clear this phone?")
            .setMessage("Remove the offline copy and pairing from this phone. Your PC stays unchanged. You can also revoke this phone in PC Settings.")
            .setNegativeButton("Cancel", null)
            .setPositiveButton("Clear phone data") { _, _ -> erase() }
            .setOnDismissListener { confirming = null }
            .show()
    }

    private fun erase() {
        lock()
        autoUnlock = false
        val signal = CancellationSignal()
        prompt = signal
        worker.execute {
            val result = runCatching { wallet.erase() }
            runOnUiThread {
                if (!signal.isCanceled) {
                    prompt = null
                    message.text = if (result.isSuccess) "Phone cleared. Unlock to pair again."
                        else "Could not clear the phone. Clear storage in Android Settings."
                }
            }
        }
    }

    private fun action(op: String) {
        val view = reader ?: return
        if (op == "forget") {
            // The bundled reader has already shown its disconnect dialog.
            erase()
            return
        }
        if (view.busy || permissionAction != null || scanner != null) return
        val paired = view.session.status().getBoolean("paired")
        if ((op == "pair") == paired) return
        val permissions = mutableListOf<String>()
        if (op == "pair") permissions.add(Manifest.permission.CAMERA)
        if (Build.VERSION.SDK_INT >= 37) permissions.add("android.permission.ACCESS_LOCAL_NETWORK")
        val needed = permissions.filter { checkSelfPermission(it) != PackageManager.PERMISSION_GRANTED }
        if (needed.isNotEmpty()) {
            if (op == "auto") {
                view.notify(false, "Allow local network access to refresh. Tap Refresh to retry.")
                return
            }
            permissionAction = op
            requestPermissions(needed.toTypedArray(), 10)
        } else if (op == "pair") startScan() else transfer(null)
    }

    override fun onRequestPermissionsResult(code: Int, permissions: Array<out String>, results: IntArray) {
        super.onRequestPermissionsResult(code, permissions, results)
        val op = permissionAction ?: return
        permissionAction = null
        if (code == 10 && results.isNotEmpty() && results.all { it == PackageManager.PERMISSION_GRANTED }) {
            action(op)
        } else reader?.notify(false, if (op == "pair") "Allow camera and local network access in Android Settings to pair."
            else "Allow local network access in Android Settings to refresh.")
    }

    private fun startScan() {
        reader?.web?.visibility = View.GONE
        val preview = BarcodeView(this)
        scanner = preview
        val panel = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER
            setBackgroundColor(green)
            addView(TextView(context).apply {
                text = "Scan the code under Settings → Phone access on your PC"
                gravity = Gravity.CENTER
                setTextColor(Color.WHITE)
                textSize = 16f
                setPadding(dp(18), dp(16), dp(18), dp(16))
            })
            addView(preview, LinearLayout.LayoutParams(-1, 0, 1f))
            addView(button("Cancel") { stopScan() })
        }
        root.addView(panel)
        preview.decoderFactory = DefaultDecoderFactory(listOf(BarcodeFormat.QR_CODE))
        preview.decodeSingle(object : BarcodeCallback {
            override fun barcodeResult(result: BarcodeResult) {
                if (scanner !== preview || !foreground) return
                stopScan()
                transfer(result.text)
            }
        })
        if (foreground) preview.resume()
    }

    private fun stopScan() {
        val preview = scanner ?: return
        scanner = null
        preview.pause()
        root.removeView(preview.parent as View)
        reader?.web?.visibility = View.VISIBLE
    }

    private fun transfer(qr: String?) {
        val view = reader ?: return
        view.notify(true)
        worker.execute {
            val error = try {
                if (qr != null) view.session.pair(qr)
                view.session.sync()
                null
            } catch (e: ReaderError) {
                e.message
            } catch (_: Exception) {
                if (qr == null) "Refresh failed. Check Wi-Fi and Phone access on your PC."
                else "Could not connect. Check Wi-Fi and scan a new pairing code."
            }
            runOnUiThread { if (reader === view) view.notify(false, error) }
        }
    }
}
