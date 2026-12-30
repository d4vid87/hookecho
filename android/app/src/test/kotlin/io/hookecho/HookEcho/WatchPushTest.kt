package io.hookecho.HookEcho

import org.json.JSONArray
import org.junit.Assert.*
import org.junit.Test

class WatchPushTest {
    @Test fun uploadOnlyGeometryAndRemovePrivateLabels() {
        val ring = JSONArray("[[-96,32],[-97,34],[-97,32]]")
        val places = listOf(
            Nws.Watch("My address", 32.0, -97.0, emptyList(), home = true, radiusMi = 5.0),
            Nws.Watch("Private", 32.0, -97.0, emptyList(), ring = ring),
        )
        val payload = WatchPush.encode(places)
        assertEquals(5.0, payload.getJSONObject(0).getDouble("radius"), 0.0)
        assertEquals(3, payload.getJSONObject(0).length())
        assertEquals(1, payload.getJSONObject(1).length())
        assertEquals(ring.toString(), payload.getJSONObject(1).getJSONArray("ring").toString())
        assertFalse(payload.toString().contains("Private"))
        assertFalse(payload.toString().contains("address"))
        assertEquals(0, WatchPush.encode(emptyList()).length())
    }
}
