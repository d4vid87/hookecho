package io.hookecho.HookEcho

import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Rect
import androidx.car.app.HostInfo
import androidx.car.app.model.MessageTemplate
import androidx.car.app.model.PaneTemplate
import androidx.car.app.testing.SessionController
import androidx.car.app.testing.TestCarContext
import androidx.lifecycle.Lifecycle
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith
import java.io.File

@RunWith(AndroidJUnit4::class)
class CarSessionTest {
    private val instrumentation = InstrumentationRegistry.getInstrumentation()

    @Test fun onlyAndroidAutoIsListedAndAnUnrelatedUidIsRejected() {
        val context = instrumentation.targetContext
        val validator = projectedHostValidator(context)
        val hosts = validator.allowedHosts
        assertEquals(setOf("com.google.android.projection.gearhead"), hosts.keys)
        assertTrue(hosts.values.single().all { it.matches(Regex("[0-9a-f]{64}")) })
        val other = instrumentation.context.applicationInfo
        assertNotEquals(android.os.Process.myUid(), other.uid)
        assertFalse(validator.isValidHost(HostInfo(other.packageName, other.uid)))
    }

    @Test fun newSessionNeverInheritsConsentAndDisconnectClearsIt() {
        instrumentation.runOnMainSync {
            repeat(2) {
                val context = TestCarContext.createCarContext(instrumentation.targetContext)
                val host = SessionController(HookEchoSession(), context, Intent())
                host.moveToState(Lifecycle.State.RESUMED)
                val screen = requireNotNull(CarDashboard.current)
                assertTrue(screen.onGetTemplate() is MessageTemplate)
                assertNull(screen.drive)
                val content = screen.mapTemplate("KFWS · 2 min ago", "Partial coverage").contentTemplate
                val pane = (content as PaneTemplate).pane
                assertEquals("Partial coverage", pane.rows.last().texts.first().toString())
                assertEquals(listOf("Mute", "Stop"), pane.actions.map { it.title.toString() })
                host.moveToState(Lifecycle.State.DESTROYED)
                assertNull(CarDashboard.current)
            }
        }
    }

    @Test fun packagedStationsAndDayNightMap() {
        val context = instrumentation.targetContext
        val sites = context.assets.open("nexrad-sites.json").bufferedReader().use { org.json.JSONArray(it.readText()) }
        assertEquals("KFWS", CarRadar.nearbySites(CarPoint(32.57, -97.30), sites).first())
        val center = CarPoint(0.0, 0.0)
        val radar = Bitmap.createBitmap(620, 620, Bitmap.Config.ARGB_8888)
        val bounds = CarBounds(-31000.0, -31000.0, 31000.0, 31000.0)
        val paint = android.graphics.Paint().apply { color = Color.GREEN }
        Canvas(radar).drawCircle(410f, 210f, 70f, paint)
        val ring = listOf(CarPoint(0.19, 0.02), CarPoint(0.19, 0.23), CarPoint(-0.02, 0.23),
            CarPoint(0.0, 0.02), CarPoint(0.19, 0.02))
        val warning = CarWarning(listOf(listOf(ring)), "Tornado Warning", Long.MAX_VALUE)
        val scan = CarScan("KFWS", 1234L, bounds, radar)
        val background = listOf(false, true).map { dark ->
            val image = Bitmap.createBitmap(800, 480, Bitmap.Config.ARGB_8888)
            CarMap.draw(Canvas(image), Rect(180, 0, 800, 480), 1f, dark, center, null,
                emptyList(), scan, listOf(warning))
            // The visible area starts after a simulated host panel. Vehicle at 490,240.
            assertTrue(Color.blue(image.getPixel(490, 240)) > Color.red(image.getPixel(490, 240)))
            assertTrue(Color.green(image.getPixel(590, 140)) > Color.red(image.getPixel(590, 140)))
            assertTrue(Color.red(image.getPixel(510, 160)) > Color.green(image.getPixel(510, 160)))
            File(context.cacheDir, "map-$dark.png").outputStream().use { image.compress(Bitmap.CompressFormat.PNG, 100, it) }
            image.getPixel(205, 120)
        }
        assertTrue(Color.red(background.first()) > Color.red(background.last()))
    }
}
