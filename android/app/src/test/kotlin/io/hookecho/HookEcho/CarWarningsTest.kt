package io.hookecho.HookEcho

import java.time.Instant
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.*
import org.junit.Test

class CarWarningsTest {
    @Test fun dashboardShowsWarningEvenWhenSpeechAlreadyEmitted() {
        val evaluator = CarWarnings()
        val here = CarPoint(30.0, -95.0)
        val ring = listOf(CarPoint(29.0, -96.0), CarPoint(31.0, -96.0), CarPoint(31.0, -94.0),
            CarPoint(29.0, -94.0), CarPoint(29.0, -96.0))
        val bulletin = CarWarning(listOf(listOf(ring)), "Tornado Warning", 3000L)
        evaluator.update(here, null, listOf(bulletin), 1000L)
        assertTrue(evaluator.update(here, null, listOf(bulletin), 2000L).isEmpty())
        assertEquals("Tornado Warning here", evaluator.status)
        evaluator.update(here, null, listOf(bulletin), 4000L)
        assertNull(evaluator.status)
    }

    private val now = Instant.parse("2027-01-01T12:00:00Z").toEpochMilli()
    private val inside = CarPoint(32.5, -96.5)
    private val near = CarPoint(32.5, -97.01)
    private val ledger = CarWarnings()

    private fun warning(id: String = "A") = JSONObject("""
        {"type":"Feature","geometry":{"type":"Polygon","coordinates":[[
          [-97,32],[-96,32],[-96,33],[-97,33],[-97,32]]]},
         "properties":{"id":"$id","status":"Actual","messageType":"Alert",
          "event":"Severe Thunderstorm Warning","effective":"2027-01-01T11:45:00Z",
          "expires":"2027-01-01T12:45:00Z","parameters":{
            "VTEC":["/O.NEW.KFWD.SV.W.0001.270101T1145Z-270101T1245Z/"],
            "maxHailSize":["1.75"],"maxWindGust":["70 MPH"]}}}
    """)

    private fun feed(vararg features: JSONObject) = JSONObject()
        .put("updated", "2027-01-01T11:59:00Z").put("features", JSONArray(features.toList()))

    private fun parse(vararg features: JSONObject) = CarWarningFeed.parse(feed(*features), now)

    @Test fun pendingVoiceStopsOnExpirationCancellationOrLeavingTheArea() {
        val warnings = parse(warning()).warnings
        val expiry = warnings.single().expiresMillis
        for (cancel in listOf(true, false)) {
            val session = CarWarnings()
            assertEquals(1, session.update(inside, null, warnings, expiry - 2000).size)
            assertEquals(expiry, session.speechDeadline)
            assertTrue(session.update(inside, null, warnings, expiry - 1000).isEmpty())
            assertEquals(expiry, session.speechDeadline)
            if (cancel) session.update(inside, null, emptyList(), expiry - 500)
            else session.update(near, null, warnings, expiry - 500)
            assertNull(session.speechDeadline)
        }
        ledger.update(inside, null, warnings, expiry - 500)
        assertTrue(ledger.update(inside, null, warnings, expiry).isEmpty())
        assertNull(ledger.speechDeadline)
    }

    @Test fun onlyProjectedApproachThenEntryThenSignificantUpgradeSpeak() {
        val warnings = parse(warning()).warnings
        fun move(point: CarPoint, heading: Double?) = ledger.update(point, heading, warnings, now)
        assertTrue(move(CarPoint(32.5, -97.03), 90.0).isEmpty())
        assertTrue(move(near, null).isEmpty())
        assertTrue(move(near, 270.0).isEmpty())
        assertTrue(move(near, 0.0).isEmpty())
        val approach = move(near, 90.0).single()
        assertTrue(approach.contains("Severe Thunderstorm Warning"))
        assertTrue(approach.contains("within a mile"))
        assertTrue(approach.contains("1.75") && approach.contains("70"))
        assertTrue(move(near, 90.0).isEmpty())
        assertTrue(move(inside, null).single().contains("inside", ignoreCase = true))
        assertTrue(move(near, 90.0).isEmpty())
        assertTrue(move(inside, 90.0).isEmpty())
        val next = warning("B")
        val params = next.getJSONObject("properties").getJSONObject("parameters")
        params.put("VTEC", JSONArray().put("/O.CON.KFWD.SV.W.0001.000000T0000Z-270101T1245Z/"))
        assertTrue(ledger.update(inside, null, parse(next).warnings, now).isEmpty())
        params.put("thunderstormDamageThreat", JSONArray().put("DESTRUCTIVE"))
        val upgraded = parse(next).warnings
        assertTrue(ledger.update(inside, null, upgraded, now).single().contains("destructive", true))
        assertTrue(ledger.update(inside, null, upgraded, now).isEmpty())
        assertTrue(CarWarnings().update(inside, null, upgraded, now + 45 * 60_000).isEmpty())
    }

    @Test fun approachFromHoleAndMultiPolygonUseTheSameGeometryAsTheMap() {
        val feature = warning()
        val geometry = feature.getJSONObject("geometry")
        val rings = geometry.getJSONArray("coordinates")
        rings.put(JSONArray("[[-96.51,32.4],[-96.49,32.4],[-96.49,32.6],[-96.51,32.6],[-96.51,32.4]]"))
        geometry.put("type","MultiPolygon").put("coordinates", JSONArray().put(rings)
            .put(JSONArray("[[[-95,32],[-94,32],[-94,33],[-95,33],[-95,32]]]")))
        val warnings = parse(feature).warnings
        assertEquals(2, warnings.single().polygons.size)
        assertEquals(CarPoint(32.4, -96.51), warnings.single().polygons.first()[1].first())
        assertTrue(ledger.update(inside, null, warnings, now).isEmpty())
        assertTrue(ledger.update(inside, 90.0, warnings, now).single().contains("within a mile"))
        assertTrue(ledger.update(CarPoint(32.5, -94.5), null, warnings, now).single().contains("inside", true))
    }

    @Test fun cancellationAndReplacementApplyRegardlessOfOrderOrMissingGeometry() {
        val cancel = JSONObject("""{"properties":{"id":"C","messageType":"Cancel","status":"Actual",
          "references":[{"@id":"https://api.weather.gov/alerts/A"}]}}""")
        assertTrue(parse(cancel, warning()).warnings.isEmpty())
        cancel.getJSONObject("properties").put("status", "Test")
        assertEquals(1, parse(warning(), cancel).warnings.size)
        val update = warning("B")
        update.getJSONObject("properties").put("messageType", "Update")
            .put("references", JSONArray().put(JSONObject().put("identifier","A")))
        update.getJSONObject("geometry").put("coordinates",
            JSONArray("[[[-95,32],[-94,32],[-94,33],[-95,33],[-95,32]]]"))
        val current = parse(warning(), update)
        assertFalse(current.partial)
        assertEquals(1, current.warnings.size)
        assertTrue(ledger.update(inside, null, current.warnings, now).isEmpty())
    }

    @Test fun futureEndedTestOrTerminatedWarningsNeverSpeak() {
        fun with(key: String, value: String) = warning().apply { getJSONObject("properties").put(key, value) }
        val terminated = warning()
        terminated.getJSONObject("properties").getJSONObject("parameters")
            .put("VTEC", JSONArray().put("/O.CAN.KFWD.SV.W.0001.000000T0000Z-270101T1245Z/"))
        assertTrue(parse(with("effective", "2027-01-01T12:01:00Z"),
            with("expires","2027-01-01T12:00:00Z"), with("ends","2027-01-01T11:59:00Z"),
            with("status", "Test"), with("event","Tornado Watch"), terminated).warnings.isEmpty())
    }

    @Test fun aFixExactlyOnAnEdgeCountsAsEntryRegardlessOfHeading() {
        val warnings = parse(warning()).warnings
        for (heading in listOf(null, 0.0, 90.0, 180.0, 270.0)) {
            val alert = CarWarnings().update(CarPoint(32.5, -96.0), heading, warnings, now)
            assertTrue("Eastern edge, heading $heading", alert.singleOrNull()?.contains("inside") == true)
        }
    }

    @Test fun observedTornadoSupersedesRadarIndicationWithoutReadingUnverifiedText() {
        val alert = warning()
        val properties = alert.getJSONObject("properties").put("event", "Tornado Warning")
        val parameters = properties.getJSONObject("parameters")
            .put("maxHailSize", JSONArray().put("unknown")).put("maxWindGust", JSONArray().put("90 KT"))
            .put("tornadoDetection", JSONArray().put("RADAR INDICATED"))
        fun update() = ledger.update(inside, null, parse(alert).warnings, now)
        val first = update().single()
        assertFalse(first.contains("observed", true) || first.contains("unknown") || first.contains("90"))
        parameters.put("tornadoDetection", JSONArray().put("OBSERVED"))
        assertTrue(update().single().contains("Tornado observed"))
        assertTrue(update().isEmpty())
    }

    @Test fun missingGeometryAndTruncationArePartialAndStaleResponsesFail() {
        val missing = warning("B").put("geometry", JSONObject.NULL)
        val broken = warning("C")
        broken.getJSONObject("geometry").put("coordinates", JSONArray("[[[0,0],[0,92],[1,2],[0,0]]]"))
        val result = parse(missing, broken, warning())
        assertTrue(result.partial)
        assertEquals(1, result.warnings.size)
        val page = feed().put("pagination", JSONObject().put("next", "more"))
        assertTrue(CarWarningFeed.parse(page, now).partial)
        assertFalse(parse().partial)
        assertThrows(IllegalArgumentException::class.java) {
            CarWarningFeed.parse(feed(warning()).put("updated", "2027-01-01T11:00:00Z"), now)
        }
    }
}
