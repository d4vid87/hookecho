package io.hookecho.HookEcho

import org.junit.Assert.*
import org.junit.Test

class WatchMessagingTest {
    private val places = listOf(
        Nws.Watch("Local name", 32.0, -97.0, emptyList(), radiusMi = 10.0),
        Nws.Watch("Another", 33.0, -96.0, emptyList()),
    )
    private val now = 1798673164824L
    private val warning = mapOf(
        "kind" to "warning", "until" to (now + 80000).toString(), "expires" to (now + 600000).toString(),
        "event" to "Flash Flood Warning", "change" to "Warning", "bulletin" to "urn:test:123",
        "place" to "0", "revision" to WatchPush.revision(places),
    )

    @Test fun nativeWarningResolvesLocalNameAndTier() {
        val result = requireNotNull(NativeAlert.decode(warning, places, now))
        assertEquals("Local name", result.watch.name)
        assertEquals(Nws.TIER_WARNING, result.alert.tier)
        val emergency = requireNotNull(NativeAlert.decode(warning + ("event" to "Flash Flood Emergency"), places, now))
        assertEquals(Nws.TIER_EMERGENCY, emergency.alert.tier)
    }

    @Test fun dropExpiredAndStaleWatchAreas() {
        assertNull(NativeAlert.decode(warning, places, now + 90000))
        assertNull(NativeAlert.decode(warning + ("expires" to now.toString()), places, now))
        assertNull(NativeAlert.decode(warning, places.reversed(), now))
        assertNull(NativeAlert.decode(warning, places.drop(1), now))
        assertNull(NativeAlert.decode(warning + ("place" to "2"), places, now))
        assertNull(NativeAlert.decode(warning + ("event" to "Test"), places, now))
        assertNull(NativeAlert.decode(warning + ("kind" to "test"), places, now))
        assertEquals(WatchPush.revision(places), WatchPush.revision(places.map { it.copy(name = "") }))
    }
}
