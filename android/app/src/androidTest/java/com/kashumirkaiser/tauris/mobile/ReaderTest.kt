package com.kashumirkaiser.tauris.mobile

import android.os.SystemClock
import android.view.KeyEvent
import android.widget.TextView
import androidx.test.uiautomator.By
import androidx.test.core.app.ActivityScenario
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.uiautomator.UiDevice
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Assume.assumeTrue
import org.junit.Test
import java.io.File
import java.security.SecureRandom
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit

class ReaderTest {
    private val context = InstrumentationRegistry.getInstrumentation().targetContext

    @Test fun requirePinnedPrivateAddress() {
        val code = "a".repeat(64)
        fun config(host: String) = JSONObject()
            .put("v", 1).put("port", 42387).put("host", host).put("code", code).put("pin", code).toString()
        for (ip in listOf("127.0.0.1", "192.168.0.1/other", "example.com", "203.0.113.1", "10.0.0.300")) {
            assertTrue(runCatching { PhoneConnection.parseQr(config(ip)) }.isFailure)
        }
        val first = PhoneConnection.parseQr(config("192.168.0.1"))
        val second = PhoneConnection.parseQr(config("192.168.0.1"))
        assertNotEquals(first.getString("token"), second.getString("token"))
    }

    @Test fun liveServerAndOfflineCopy() {
        val qr = File(context.dataDir, "test-pair.json")
        assumeTrue(InstrumentationRegistry.getArguments().getString("fixture") == "true")
        assertTrue("The emulator fixture is required", qr.isFile)
        val dir = File(context.noBackupFilesDir, "instrumentation").apply { mkdirs() }
        val key = ByteArray(32).also { SecureRandom().nextBytes(it) }
        val config = qr.readText()
        val bad = JSONObject(config).put("pin", "0".repeat(64))
        try {
            lateinit var id: String
            Session(context, dir, key.clone()).use { app ->
                assertTrue(runCatching { app.pair(bad.toString()) }.isFailure)
                assertFalse(app.status().getBoolean("paired"))
                app.pair(config)
                app.sync()
                val manifest = app.status().getJSONObject("manifest")
                val doc = manifest.getJSONArray("documents").getJSONObject(0)
                id = doc.getString("id")
                assertTrue(app.read("document", id).contains("Read the forecast."))
                val sheet = manifest.getJSONArray("sheets").getJSONObject(0)
                val grid = JSONObject(app.read("sheet", sheet.getString("id")))
                assertEquals(42, grid.getJSONObject("cells").getJSONObject("B1").getInt("value"))
                val image = manifest.getJSONArray("images").getString(0)
                assertTrue(app.image(image)!!.size > 100)
                assertNull(app.image("0".repeat(64)))
                assertTrue(runCatching { app.read("save_sheet", id) }.isFailure)
                assertTrue(runCatching { app.read("document", "../account") }.isFailure)
                val content = File(dir, "data/" + doc.getString("hash"))
                assertFalse(content.readText().contains("Read the forecast."))
                val stamp = content.lastModified()
                app.sync()
                assertEquals(stamp, content.lastModified())
                // Damage a single blob. The failed read must allow a clean re-download.
                content.writeBytes(ByteArray(40))
                assertTrue(runCatching { app.read("document", id) }.isFailure)
                app.sync()
                assertTrue(app.read("document", id).contains("Read the forecast."))
                File(dir, "index.new").writeText("partial write")
            }
            val start = SystemClock.elapsedRealtime()
            Session(context, dir, key.clone()).use { offline ->
                val list = JSONArray(offline.read("deadlines", null))
                assertEquals("Quarterly review", list.getJSONObject(0).getString("title"))
                assertTrue(offline.read("document", id).contains("Read the forecast."))
                android.util.Log.i("TaurisTest", "Offline index and two item reads ${SystemClock.elapsedRealtime()-start} ms")
            }
            assertTrue(runCatching { Session(context, dir, ByteArray(32)).close() }.isFailure)
        } finally {
            key.fill(0)
            dir.deleteRecursively()
            qr.delete()
        }
    }

    // Run on the disposable emulator only, with its temporary test screen lock.
    @Test fun gateAndBundledReader() {
        assumeTrue(InstrumentationRegistry.getArguments().getString("fixture") == "true")
        val device = UiDevice.getInstance(InstrumentationRegistry.getInstrumentation())
        // The disposable AVD can surface a launcher ANR while initializing
        // software rendering. Never dismiss errors belonging to Tauris.
        fun closeFrozenLauncher(): Boolean {
            val frozen = device.hasObject(By.textContains("Quickstep isn't responding")) ||
                device.hasObject(By.textContains("Launcher isn't responding"))
            if (frozen) {
                device.findObject(By.text("Close app"))?.click()
                SystemClock.sleep(900)
            }
            return frozen
        }
        closeFrozenLauncher()
        val lock = requireNotNull(context.getSystemService(android.app.KeyguardManager::class.java))
        if (lock.isDeviceLocked) {
            device.wakeUp()
            device.executeShellCommand("wm dismiss-keyguard")
            SystemClock.sleep(800)
            for (n in listOf(2, 4, 6, 8)) device.pressKeyCode(KeyEvent.KEYCODE_0 + n)
            device.pressEnter()
            SystemClock.sleep(1200)
        }
        assertFalse("Emulator keyguard is still showing", lock.isDeviceLocked)
        ActivityScenario.launch(MainActivity::class.java).use { activity ->
            fun report(stage: String) {
                val labels = device.findObjects(By.text(java.util.regex.Pattern.compile(".+")))
                    .take(8).map { it.text?.take(60) }
                android.util.Log.i("TaurisTest", "$stage ${device.currentPackageName} $labels")
                activity.onActivity { host ->
                    val message = MainActivity::class.java.getDeclaredField("message")
                        .apply { isAccessible = true }.get(host) as TextView
                    android.util.Log.i("TaurisTest", "Gate: ${message.text}, reader: ${reader(host) != null}")
                    reader(host)?.web?.evaluateJavascript("document.readyState + ' ' + document.body.innerText.slice(0,160)") {
                        android.util.Log.i("TaurisTest", "Onboarding: $it")
                    }
                }
            }
            val start = SystemClock.elapsedRealtime()
            val ready = CountDownLatch(1)
            // The emulator can also display the Android lock screen while
            // starting up. Its package is the same as the app credential pad.
            // Only enter credentials once Tauris's own prompt has appeared.
            var entered = false
            while (SystemClock.elapsedRealtime() < start + 45000 && ready.count > 0) {
                if (closeFrozenLauncher()) continue
                if (!entered && device.hasObject(By.textContains("Access your offline workspace"))) {
                    report("Prompt")
                    // AOSP can present an EditText with a hardware keyboard.
                    // The Pixel image instead presents a SystemUI number pad.
                    SystemClock.sleep(1000)
                    device.findObject(By.clazz("android.widget.EditText"))?.click()
                    val groups = listOf("ABC", "GHI", "MNO", "TUV")
                    for ((index, n) in listOf(2, 4, 6, 8).withIndex()) {
                        val button = device.findObject(By.res("com.android.systemui", "key$n"))
                            ?: device.findObject(By.desc(n.toString()))
                            ?: device.findObject(By.textContains(groups[index]))
                        if (button != null) button.click() else device.pressKeyCode(KeyEvent.KEYCODE_0 + n)
                    }
                    val done = device.findObject(By.res("com.android.systemui", "key_enter"))
                        ?: device.findObject(By.descContains("Enter"))
                        ?: device.findObject(By.descContains("Confirm"))
                    if (done != null) done.click() else device.pressEnter()
                    SystemClock.sleep(1500)
                    if (device.hasObject(By.textContains("Access your offline workspace"))) {
                        // Some system IMEs handle key events only through the
                        // focused editor. Retry once if authentication is pending.
                        report("Prompt still visible")
                        SystemClock.sleep(2000)
                        val input = device.findObject(By.clazz("android.widget.EditText"))
                        if (input != null && device.hasObject(By.textContains("Access your offline workspace"))) {
                            input.click()
                            device.executeShellCommand("input keyevent 67 67 67 67")
                            device.executeShellCommand("input text 2468")
                            device.executeShellCommand("input keyevent 66")
                        }
                    }
                    entered = true
                }
                SystemClock.sleep(250)
                activity.onActivity { host ->
                    reader(host)?.web?.evaluateJavascript("document.body.innerText.includes('Scan pairing code')") {
                        if (it == "true") ready.countDown()
                    }
                }
            }
            if (ready.count > 0) report("Timeout")
            assertTrue("Secure unlock did not reach the bundled reader", ready.await(1, TimeUnit.SECONDS))
            android.util.Log.i("TaurisTest", "First reader including PIN entry ${SystemClock.elapsedRealtime()-start} ms")
            activity.moveToState(androidx.lifecycle.Lifecycle.State.CREATED)
            activity.onActivity { host -> assertNull(reader(host)) }
        }
    }

    private fun reader(host: MainActivity) = MainActivity::class.java.getDeclaredField("reader")
        .apply { isAccessible = true }.get(host) as ReaderView?
}
