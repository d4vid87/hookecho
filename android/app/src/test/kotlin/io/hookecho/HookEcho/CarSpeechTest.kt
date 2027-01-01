package io.hookecho.HookEcho

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class CarSpeechTest {
    @Test fun voiceCannotStartAnExpiredWarningDuringWarmup() {
        val queue = CarSpeechQueue()
        queue.offer(listOf("Warning."), 100L, 400L)
        assertNull(queue.take(400L))
        queue.offer(listOf("Warning."), 500L, 900L)
        assertEquals(listOf("Warning."), queue.take(899L))
    }

    @Test fun overlappingWarningsRenderAsIndividualUtterancesInPriorityOrder() {
        val queue = CarSpeechQueue()
        queue.offer(listOf("Tornado.", "Tornado.", "Wind.", "Flood."), 10)
        assertEquals(listOf("Tornado.", "Wind.", "Flood."), queue.take(20))
    }

    @Test fun pendingSpeechUsesOnlyTheLatestWarningAndPlaysOnce() {
        val queue = CarSpeechQueue()
        queue.offer(listOf("Warning nearby."), 100)
        queue.offer(listOf("Warning upgraded.", "Warning upgraded.", " ", "Hail reported."), 200)
        queue.offer(emptyList(), 300)
        assertEquals(listOf("Warning upgraded.", "Hail reported."), queue.take(400))
        assertNull(queue.take(401))
    }

    @Test fun slowStartupOrMuteCannotReplayAnOldWarning() {
        val queue = CarSpeechQueue()
        queue.offer(listOf("Warning nearby."), 800)
        assertNull(queue.take(16_000))
        queue.offer(listOf("Entering a warning."), 17_000)
        queue.clear()
        assertNull(queue.take(17_100))
    }
}
