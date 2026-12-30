package io.hookecho.HookEcho

import org.junit.Assert.*
import org.junit.Test
import java.util.concurrent.CountDownLatch
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger

class AlertPollerTest {
    @Test fun optedInWarningsSkipWatchesUnlessRequested() {
        assertFalse(AlertPoller.matchesTier(Nws.TIER_WATCH, false))
        assertTrue(AlertPoller.matchesTier(Nws.TIER_WATCH, true))
        assertTrue(AlertPoller.matchesTier(Nws.TIER_WARNING, false))
        assertTrue(AlertPoller.matchesTier(Nws.TIER_EMERGENCY, false))
        assertFalse(AlertPoller.matchesTier(0, true))
    }

    @Test fun sharedAreaCheckCatchesWarningsBetweenSamplesAndRespectsRadius() {
        val watches = listOf(5.0, 15.0).map { radius ->
            Nws.Watch("Place $radius", 32.0, -97.0, listOf(doubleArrayOf(32.0, -97.0)), radiusMi = radius)
        }
        var fetches = 0
        val area = Nws.areaLookup { _, _ ->
            fetches++
            org.json.JSONArray("""[{"geometry":{"type":"Polygon","coordinates":[[
              [-96.9,32.1],[-96.89,32.1],[-96.89,32.11],[-96.9,32.1]]]},
              "properties":{"event":"Flash Flood Warning","id":"a","headline":"warning"}}]""")
        }
        val matches = mutableListOf<String>()
        val pass = AlertPoller.collect(watches, Long.MAX_VALUE, { true }, { watch, alert, speech ->
            assertFalse(speech)
            matches.add(watch.name + "/" + alert.event)
        }, point = { _, _, _, _ -> Nws.AlertResponse(emptyList()) }, area = area)
        assertTrue(pass.complete)
        assertEquals(1, fetches)
        assertEquals(listOf("Place 15.0/Flash Flood Warning"), matches)
    }

    @Test fun pointMatchesStillDeliverWhenAreaFetchFails() {
        val warning = Nws.Alert("test", "Tornado Warning", "warning", Nws.TIER_WARNING)
        val places = listOf("One", "Two").map {
            Nws.Watch(it, 32.0, -97.0, listOf(doubleArrayOf(32.0, -97.0)), radiusMi = 5.0)
        }
        var requests = 0
        val seen = mutableSetOf<String>()
        var delivered = 0
        val pass = AlertPoller.collect(places, Long.MAX_VALUE, { true }, { _, alert, _ ->
            AlertPoller.deliverIfNew(seen, alert, false) { delivered++; true }
        }, point = { _, _, _, _ -> Nws.AlertResponse(listOf(warning)) },
            area = Nws.areaLookup { _, _ -> requests++; error("NWS unavailable") })
        assertEquals(1, requests)
        assertEquals(1, delivered)
        assertFalse(pass.complete)
        assertEquals(listOf("One", "Two"), pass.incomplete)
    }

    @Test fun polygonZonesCatchEdgeCrossingsAndRejectHoles() {
        fun zone(points: String) = Nws.Watch("Zone", 0.0, 0.0, listOf(doubleArrayOf(0.0, 0.0)),
            ring = org.json.JSONArray(points))
        val area = Nws.areaLookup { _, _ ->
            org.json.JSONArray("""[{"geometry":{"type":"Polygon","coordinates":[
                [[-2,-1],[2,-1],[2,1],[-2,1],[-2,-1]],
                [[-0.5,-0.5],[0.5,-0.5],[0.5,0.5],[-0.5,0.5],[-0.5,-0.5]]]},
                "properties":{"event":"Tornado Warning","id":"test"}}]""")
        }
        val zones = listOf(
            zone("[[1,-2],[1.1,-2],[1.1,2],[1,2]]").copy(name = "Crossing"),
            zone("[[0,0],[0.1,0],[0.1,0.1],[0,0.1]]").copy(name = "Hole"),
            zone("[[-3,-3],[3,-3],[3,3],[-3,3]]").copy(name = "Enclosing"),
            zone("[[3,0],[4,0],[4,1],[3,1]]").copy(name = "Outside"),
        )
        val matches = mutableListOf<String>()
        val pass = AlertPoller.collect(zones, Long.MAX_VALUE, { true }, { watch, _, _ -> matches.add(watch.name) },
            point = { _, _, _, _ -> Nws.AlertResponse(emptyList()) }, area = area)
        assertTrue(pass.complete)
        assertEquals(listOf("Crossing", "Enclosing"), matches)
    }

    @Test fun overlappingSchedulesShareRequestsAndSeenTransaction() {
        val poller = AlertPoller()
        val entered = CountDownLatch(1)
        val release = CountDownLatch(1)
        val runs = AtomicInteger()
        val notifications = AtomicInteger()
        var savedSeen: Set<String> = emptySet()
        val pool = Executors.newFixedThreadPool(3)
        try {
            fun poll() = poller.run("coverage", { true }) {
                runs.incrementAndGet()
                val seen = savedSeen.toMutableSet()
                entered.countDown()
                check(release.await(2, TimeUnit.SECONDS))
                if (seen.add("warning")) notifications.incrementAndGet()
                savedSeen = seen
                AlertPoller.Result(successfulRequests = 1, hot = true)
            }
            val service = pool.submit<AlertPoller.Result?> { poll() }
            assertTrue(entered.await(2, TimeUnit.SECONDS))
            val alarm = pool.submit<AlertPoller.Result?> { poll() }
            val widget = pool.submit<AlertPoller.Result?> { poll() }
            release.countDown()
            val result = service.get(2, TimeUnit.SECONDS)
            assertSame(result, alarm.get(2, TimeUnit.SECONDS))
            assertSame(result, widget.get(2, TimeUnit.SECONDS))
            assertEquals(1, runs.get())
            assertEquals(1, notifications.get())
            assertEquals(setOf("warning"), savedSeen)
        } finally { release.countDown(); pool.shutdownNow() }
    }

    @Test fun cancellationDoesNotBlockOtherCallersOrReuseAnAbandonedPass() {
        val poller = AlertPoller()
        val ownerEntered = CountDownLatch(1)
        val release = CountDownLatch(1)
        val pool = Executors.newFixedThreadPool(2)
        try {
            val owner = pool.submit<AlertPoller.Result?> {
                poller.run("same", { true }) {
                    ownerEntered.countDown()
                    release.await(2, TimeUnit.SECONDS)
                    AlertPoller.Result(cancelled = true)
                }
            }
            assertTrue(ownerEntered.await(2, TimeUnit.SECONDS))
            val waiter = pool.submit<AlertPoller.Result?> { poller.run("same", { false }) { error("cancelled waiter ran") } }
            assertNull(waiter.get(1, TimeUnit.SECONDS))
            release.countDown()
            assertTrue(owner.get(2, TimeUnit.SECONDS)!!.cancelled)
            val replacement = poller.run("same", { true }) { AlertPoller.Result(successfulRequests = 2) }
            assertEquals(2, replacement!!.successfulRequests)
        } finally { release.countDown(); pool.shutdownNow() }
    }

    @Test fun failuresReleaseThePollAndChangedCoverageDoesNotUseCachedAnswers() {
        var now = 1L
        val poller = AlertPoller { now }
        assertTrue(runCatching { poller.run("a", { true }) { error("provider failed") } }.isFailure)
        assertEquals(1, poller.run("a", { true }) { AlertPoller.Result(successfulRequests = 1) }!!.successfulRequests)
        assertEquals(2, poller.run("b", { true }) { AlertPoller.Result(successfulRequests = 2) }!!.successfulRequests)
        now += 6_000_000_000
        assertEquals(3, poller.run("b", { true }) { AlertPoller.Result(successfulRequests = 3) }!!.successfulRequests)
    }

    @Test fun deniedNotificationsCanBeDeliveredOncePermissionIsGranted() {
        val warning = Nws.Alert("warning", "Tornado Warning", "warning", Nws.TIER_WARNING)
        val seen = mutableSetOf<String>()
        val poller = AlertPoller { 0L }
        var attempts = 0

        fun poll(canNotify: Boolean) = poller.run("home:$canNotify", { true }) {
            if (canNotify) {
                AlertPoller.deliverIfNew(seen, warning, quiet = false) {
                    attempts++
                    true
                }
            }
            AlertPoller.Result(hot = true)
        }

        assertTrue(poll(false)!!.hot)
        assertEquals(0, attempts)
        assertTrue(seen.isEmpty())
        assertFalse(AlertPoller.deliverIfNew(seen, warning, quiet = false) { false })
        assertTrue(seen.isEmpty())

        assertTrue(poll(true)!!.hot)
        assertEquals(setOf(warning.id), seen)
        assertEquals(1, attempts)
        assertFalse(AlertPoller.deliverIfNew(seen, warning, quiet = false) { error("duplicate notification") })
    }

    @Test fun ordinaryWarningsStayUnseenDuringQuietHours() {
        val warning = Nws.Alert("warning", "Flash Flood Warning", "warning", Nws.TIER_WARNING)
        val seen = mutableSetOf<String>()
        assertFalse(AlertPoller.deliverIfNew(seen, warning, quiet = true) { error("quiet hours") })
        assertTrue(seen.isEmpty())
        assertTrue(AlertPoller.deliverIfNew(seen, warning.copy(tier = Nws.TIER_EMERGENCY), quiet = true) { true })
        assertEquals(setOf(warning.id), seen)
    }

    @Test fun tactileWarningRepeatsOnlyWhenImpactEscalates() {
        val first = org.json.JSONObject()
        val cues = mutableListOf<Boolean>()
        fun deliver(seen: org.json.JSONObject, impact: Int, eligible: Boolean = true) =
            AlertPoller.deliverTactileWarning(seen, "KFWD.TO.W.0001.2026", impact, eligible, false) {
                cues.add(it)
            }
        assertTrue(deliver(first, 0))
        val restored = org.json.JSONObject(first.toString())
        assertFalse(deliver(restored, 0))
        assertFalse(deliver(restored, 1, eligible = false))
        assertTrue(deliver(restored, 2))
        assertFalse(deliver(restored, 1))
        assertFalse(deliver(restored, 2))
        assertEquals(listOf(false, true), cues)
    }

    @Test fun deniedTactileNotificationKeepsItsPatternForRetry() {
        val seen = org.json.JSONObject()
        val key = "KFWD.TO.W.0001.2026"
        assertFalse(AlertPoller.deliverTactileWarning(seen, key, 0, false, false) { error("quiet") })
        assertFalse(AlertPoller.deliverTactileWarning(seen, key, 1, true, false) {
            assertTrue(it)
            false
        })
        assertTrue(AlertPoller.deliverTactileWarning(seen, key, 1, true, false) { it })
    }

    @Test fun centresRunBeforeRimsAndCoverageStaysPartial() {
        val watches = (1..7).map { i -> Nws.Watch("Place $i", i.toDouble(), 0.0,
            (0..6).map { sample -> doubleArrayOf(i.toDouble(), sample.toDouble()) }) }
        val points = mutableListOf<Pair<Double, Double>>()
        val result = AlertPoller.collect(watches, 100, { true }, { _, _, _ -> },
            point = { lat, lon, _, _ -> points.add(lat to lon); Nws.AlertResponse(emptyList()) },
            clock = { 0 })
        assertEquals((1..7).map { it.toDouble() to 0.0 }, points.take(7))
        assertEquals(40, result.successfulRequests)
        assertFalse(result.complete)
        assertEquals(watches.map { it.name }, result.incomplete)
    }

    @Test fun homeSpeechWinsDedupEvenWhenAnotherLocationsCentreHasTheSameAlert() {
        val watches = listOf(
            Nws.Watch("Home", 32.0, -97.0, listOf(doubleArrayOf(32.0, -97.0), doubleArrayOf(32.01, -97.0)), home = true),
            Nws.Watch("Work", 32.1, -97.0, listOf(doubleArrayOf(32.1, -97.0))),
        )
        val alert = Nws.Alert("shared", "Tornado Warning", "warning", Nws.TIER_WARNING)
        val seen = mutableSetOf<String>()
        val notified = mutableListOf<Pair<String, Boolean>>()
        val result = AlertPoller.collect(watches, Long.MAX_VALUE, { true }, { watch, value, speak ->
            if (seen.add(value.id)) notified.add(watch.name to speak)
        }, point = { lat, _, _, _ ->
            Nws.AlertResponse(if (lat == 32.0) emptyList() else listOf(alert))
        }, area = { _, _, _ -> Nws.AlertResponse(emptyList()) })
        assertTrue(result.complete)
        assertEquals(listOf("Home" to true), notified)
    }

    @Test fun deadlineOrCancellationLeavesUncheckedPlacesVisibleAndNeverAnnouncesLateResults() {
        val watches = (1..3).map { i -> Nws.Watch("Place $i", i.toDouble(), 0.0,
            listOf(doubleArrayOf(i.toDouble(), 0.0))) }
        var now = 0L
        val calls = AtomicInteger()
        val result = AlertPoller.collect(watches, 10, { true }, { _, _, _ -> },
            point = { _, _, _, _ -> calls.incrementAndGet(); now += 6; Nws.AlertResponse(emptyList()) }, clock = { now })
        assertEquals(2, calls.get())
        assertEquals(1, result.successfulRequests)
        assertEquals(listOf("Place 2", "Place 3"), result.incomplete)
        assertFalse(result.complete)

        val active = AtomicBoolean(true)
        val cancelled = AlertPoller.collect(watches, Long.MAX_VALUE, active::get, { _, _, _ -> error("late warning announced") },
            point = { _, _, _, _ -> active.set(false); Nws.AlertResponse(listOf(Nws.Alert("a", "Tornado Warning", "warning", 2))) })
        assertTrue(cancelled.cancelled)
        assertEquals(0, cancelled.successfulRequests)
        assertEquals(3, cancelled.incomplete.size)
    }

    @Test fun laterCentresGetCheckedAfterADeadlineCutsOffTheFirstPass() {
        val watches = (1..16).map { i -> Nws.Watch("Place $i", i.toDouble(), 0.0,
            listOf(doubleArrayOf(i.toDouble(), 0.0))) }
        val warning = Nws.Alert("a", "Tornado Warning", "warning", Nws.TIER_WARNING)
        val reported = mutableListOf<String>()
        fun collect(startAt: Int): AlertPoller.Result {
            var now = 0L
            return AlertPoller.collect(watches, AlertPoller.BUDGET_NANOS, { true },
                { watch, _, _ -> reported.add(watch.name) },
                point = { lat, _, _, _ ->
                    now += 4_000_000_000L
                    Nws.AlertResponse(if (lat == 16.0) listOf(warning) else emptyList())
                }, clock = { now }, startAt = startAt)
        }

        val first = collect(0)
        assertTrue("Place 16" in first.incomplete)
        assertTrue(reported.isEmpty())
        val second = collect(first.nextRequest)
        assertFalse("Place 16" in second.incomplete)
        assertEquals(listOf("Place 16"), reported)
        assertFalse(second.complete)
    }

    @Test fun laterCentresGetCheckedWithoutExceedingTheRequestCap() {
        val watches = (1..42).map { i -> Nws.Watch("Place $i", i.toDouble(), 0.0,
            listOf(doubleArrayOf(i.toDouble(), 0.0))) }
        val checked = mutableListOf<Int>()
        fun collect(startAt: Int) = AlertPoller.collect(watches, Long.MAX_VALUE, { true }, { _, _, _ -> },
            point = { lat, _, _, _ -> checked.add(lat.toInt()); Nws.AlertResponse(emptyList()) },
            startAt = startAt)

        val first = collect(0)
        assertEquals((1..40).toList(), checked)
        assertEquals(listOf("Place 41", "Place 42"), first.incomplete)
        checked.clear()
        val second = collect(first.nextRequest)
        assertEquals(listOf(41, 42), checked.take(2))
        assertEquals(40, checked.size)
        assertFalse(second.complete)
    }

    @Test fun resumedPassChecksHomeFirstWithoutStarvingLaterPlaces() {
        val home = Nws.Watch("Home", 0.0, 0.0, listOf(doubleArrayOf(0.0, 0.0)), home = true)
        val watches = listOf(home) + (1..42).map { i -> Nws.Watch("Place $i", i.toDouble(), 0.0,
            listOf(doubleArrayOf(i.toDouble(), 0.0))) }
        val warning = Nws.Alert("a", "Tornado Warning", "warning", Nws.TIER_WARNING)
        val attempted = mutableListOf<Int>()
        val heard = mutableListOf<Pair<String, Boolean>>()
        val seen = mutableSetOf<String>()
        fun collect(startAt: Int): AlertPoller.Result {
            var now = 0L
            return AlertPoller.collect(watches, AlertPoller.BUDGET_NANOS, { true }, { watch, alert, speak ->
                if (seen.add(alert.id)) heard.add(watch.name to speak)
            }, point = { lat, _, _, _ ->
                attempted.add(lat.toInt())
                Nws.AlertResponse(if (startAt != 0 && lat == 42.0) listOf(warning) else emptyList())
            }, area = { _, deadline, _ ->
                attempted.add(-1)
                if (startAt == 0) Nws.AlertResponse(emptyList()) else {
                    assertTrue("Home consumed the whole pass budget", deadline < AlertPoller.BUDGET_NANOS)
                    now = deadline - 1
                    Nws.AlertResponse(listOf(warning))
                }
            }, clock = { now }, startAt = startAt)
        }

        val first = collect(0)
        assertEquals(40, attempted.size)
        assertTrue("Place 42" in first.incomplete)
        attempted.clear()
        val second = collect(first.nextRequest)
        assertEquals(-1, attempted.first())
        assertEquals(1, attempted.count { it == -1 })
        assertEquals(40, attempted.size)
        assertFalse("Place 42" in second.incomplete)
        assertEquals(listOf("Home" to true), heard)
    }
}
