package io.hookecho.HookEcho

import org.junit.Assert.*
import org.junit.Test

class CarViewTest {
    @Test fun locationRequiresAnEnabledAppAndVisibleNotificationChannel() {
        assertFalse(canShowDriveNotification(false, 2))
        assertFalse(canShowDriveNotification(true, null))
        assertFalse(canShowDriveNotification(true, 0))
        assertTrue(canShowDriveNotification(true, 2))
    }

    @Test fun mustGetNewFixAfterReenablingGps() {
        val fixes = CarFixes()
        val point = CarPoint(32.7, -97.3)
        assertTrue(fixes.accept(point, 5f, 1_000, 1_000))
        fixes.clear(2_000)
        assertNull(fixes.current(2_001))
        assertFalse(fixes.accept(point, 5f, 1_500, 2_001))
        assertTrue(fixes.accept(point, 5f, 3_000, 3_010))
    }

    @Test fun reconnectCannotReviveStaleWarningsWhileReplacementLoads() {
        val feed = CarFeed<String>()
        assertTrue(feed.start(0, false))
        feed.complete("retired", 100)
        assertTrue(feed.start(180_000, false))
        assertNull(feed.fresh(180_001))
        feed.complete("replacement", 181_000)
        assertEquals("replacement", feed.fresh(181_001))
    }

    @Test fun feedStopsOnCancellationAndRejectsOutOfDateResponses() {
        val feed = CarFeed<String>()
        assertTrue(feed.start(1000, false))
        assertFalse(feed.start(2000, true))
        feed.complete("first", 3000)
        assertEquals("first", feed.fresh(8000))
        assertFalse(feed.start(9000, false))
        assertTrue(feed.start(65000, false))
        feed.complete(null, 66000)
        assertNull(feed.fresh(67000))
        assertTrue(feed.failed)
        assertEquals("first", feed.value)
        assertTrue(feed.start(130000, false))
        feed.complete("second", 131000)
        assertNull(feed.fresh(300000))
        feed.close()
        feed.complete("late", 300001)
        assertNull(feed.value)
        assertFalse(feed.start(300002, true))
    }

    @Test fun radarAndPositionShareTheRoadTileProjection() {
        val viewport = CarView(CarPoint(0.0, 0.0), 320.0, 280.0, 620.0)
        assertEquals(320.0, viewport.x(0.0), 0.01)
        assertEquals(280.0, viewport.y(0.0), 0.01)
        assertEquals(420.0, viewport.x(CarMercator.x(0.089831528)), 0.01)
        assertEquals(180.0, viewport.y(CarMercator.y(0.08983149)), 0.01)
        val north = CarView(CarPoint(60.0, -148.0), 60.0, 90.0, 620.0)
        assertEquals(160.0, north.x(CarMercator.x(-148.0) + 20000.0), 0.01)
        assertEquals(90.0, north.y(8399737.89), 0.01)
    }

    @Test fun rejectsOldFixesOrPoorAccuracyAndStopsOnLoss() {
        val fixes = CarFixes()
        val now = 200_000L
        val point = CarPoint(32.7, -97.3)
        assertFalse(fixes.accept(point, 14f, now - 90_000, now))
        assertFalse(fixes.accept(point, 3000f, now, now))
        assertFalse(fixes.accept(CarPoint(99.0, 0.0), 10f, now, now))
        assertTrue(fixes.accept(point, 20f, now, now))
        assertFalse(fixes.accept(CarPoint(32.8, -97.5), 25f, now - 500, now))
        assertEquals(point, fixes.current(now + 1000))
        assertNull(fixes.current(now + 31_000))
    }

    @Test fun neverPresentOldOrFutureScansAsCurrent() {
        assertEquals("No radar", scanAge(null, 5000L))
        assertEquals("Time unknown", scanAge(7000L, 5000L))
        assertEquals("2 min ago", scanAge(10000L, 130000L))
        assertEquals("Stale · 16 min", scanAge(10000L, 970000L))
    }
}
