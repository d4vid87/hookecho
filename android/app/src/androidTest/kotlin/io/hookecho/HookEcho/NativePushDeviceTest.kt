package io.hookecho.HookEcho

import android.app.Notification
import android.app.NotificationManager
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith

/** Only tests local rendering. An actual FCM send must be verified separately. */
@RunWith(AndroidJUnit4::class)
class NativePushDeviceTest {
    @Test fun rendersNativeTestAndRejectsExpiredMessage() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val manager = context.getSystemService(NotificationManager::class.java)
        val data = mapOf("kind" to "test", "area" to "false", "until" to (System.currentTimeMillis() + 60000).toString())
        assertFalse(WatchMessagingService.display(context, data + ("until" to "0")))
        assertTrue(WatchMessagingService.display(context, data))
        try {
            val record = (1..30).firstNotNullOfOrNull {
                Thread.sleep(100)
                manager.activeNotifications.firstOrNull { it.tag == "native-push-test" }
            } ?: error("The app did not post its native notification")
            assertEquals(context.packageName, record.packageName)
            assertEquals(AlertService.CH_WARNING, record.notification.channelId)
            assertEquals("HookEcho · Push test", record.notification.extras.getString(Notification.EXTRA_TITLE))
            assertTrue(record.notification.extras.getString(Notification.EXTRA_TEXT)!!.startsWith("Test only."))
            assertEquals(context.packageName, record.notification.contentIntent.creatorPackage)
            assertTrue(record.notification.contentIntent.isImmutable)
        } finally {
            manager.cancel("native-push-test", 7)
        }
    }
}
