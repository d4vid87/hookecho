package io.hookecho.HookEcho

import android.media.AudioAttributes
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.*
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class CarSpeechDeviceTest {
    @Test fun bundledVoiceRendersAndPlaysWithoutSystemTts() {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val gate = SpeechPlayback()
        val ticket = gate.begin(0)
        val attributes = carSpeechAttributes()
        assertEquals(AudioAttributes.USAGE_NOTIFICATION_EVENT, attributes.usage)
        assertEquals(AudioAttributes.CONTENT_TYPE_SPEECH, attributes.contentType)
        PiperVoice.prepareCar(context)
        assertTrue(PiperVoice.speakCarBlocking(context, listOf("This is a test."), gate, ticket, attributes))
        assertTrue(gate.isCurrent(ticket))
    }
}
