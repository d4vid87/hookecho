package io.hookecho.HookEcho

import java.net.URL
import java.time.Instant
import org.json.JSONArray
import org.json.JSONObject

/** Nationwide polygon warnings. Neither the phone's GPS fix nor a route goes to NWS. */
internal object CarWarningFeed {
    private val events = listOf("Tornado Warning", "Severe Thunderstorm Warning", "Flash Flood Warning",
        "Flood Warning", "Snow Squall Warning", "Dust Storm Warning", "Extreme Wind Warning")
    private val endpoint = URL("https://api.weather.gov/alerts/active?status=actual&event=" +
        events.joinToString(",") { it.replace(" ", "%20") })
    private val ended = Regex("""/O\.(CAN|EXP|UPG)\..*""")
    private val mph = Regex("""(\d{1,3}) MPH""")

    fun load(nowMillis: Long): CarBulletins {
        val root = Nws.fetchCollection(endpoint, System.nanoTime() + 15_000_000_000L) {
            !Thread.currentThread().isInterrupted
        }
        return parse(root, nowMillis)
    }

    internal fun parse(root: JSONObject, nowMillis: Long): CarBulletins {
        val updated = Instant.parse(root.getString("updated")).toEpochMilli()
        require(nowMillis - updated in -300_000L..900_000L) { "Outdated NWS snapshot" }
        val features = root.getJSONArray("features")
        var partial = root.optJSONObject("pagination")?.isNull("next") == false
        val retired = mutableSetOf<String>()
        val active = mutableMapOf<String, CarWarning>()
        for (i in 0 until features.length()) {
            // Cancellations may have no geometry. Resolve references after the entire
            // pass, even if a replacement is listed before its original bulletin.
            runCatching {
                val feature = features.getJSONObject(i)
                val p = feature.getJSONObject("properties")
                if (p.getString("status") != "Actual") return@runCatching
                val type = p.getString("messageType")
                if (type == "Cancel" || type == "Update") {
                    p.optJSONArray("references")?.let { refs ->
                        for (j in 0 until refs.length()) {
                            val ref = refs.getJSONObject(j)
                            retired += ref.optString("identifier").ifBlank { ref.getString("@id") }.substringAfterLast('/')
                        }
                    }
                }
                if (type != "Alert" && type != "Update") return@runCatching
                val id = p.getString("id").substringAfterLast('/')
                require(id.isNotBlank())
                val alert = Nws.readAlert(p)
                if (alert.event !in events) return@runCatching
                val params = p.optJSONObject("parameters")
                val codes = params?.optJSONArray("VTEC")
                if (codes != null && codes.length() > 0 && (0 until codes.length()).all { j ->
                        codes.getString(j).trim().lines().all { ended.matches(it.trim()) }
                    }) return@runCatching
                fun time(field: String) = Instant.parse(p.getString(field)).toEpochMilli()
                val expires = minOf(time("expires"), if (p.isNull("ends")) Long.MAX_VALUE else time("ends"))
                if (nowMillis < time("effective") || nowMillis >= expires) return@runCatching
                active[id] = CarWarning(polygons(feature.getJSONObject("geometry")), alert.event, expires,
                    alert.eventKey, alert.impact, details(params))
            }.onFailure { partial = true }
        }
        active.keys.removeAll(retired)
        val sorted = active.values.sortedWith(compareByDescending<CarWarning> { it.event == "Tornado Warning" }
            .thenByDescending { it.impact })
        return CarBulletins(sorted, partial)
    }

    private fun polygons(geometry: JSONObject): List<List<List<CarPoint>>> {
        val coordinates = geometry.getJSONArray("coordinates")
        val polygons = when (geometry.getString("type")) {
            "Polygon" -> JSONArray().put(coordinates)
            "MultiPolygon" -> coordinates
            else -> error("Missing alert polygon")
        }
        require(polygons.length() > 0)
        return List(polygons.length()) { i ->
            val rings = polygons.getJSONArray(i)
            require(rings.length() > 0)
            List(rings.length()) { j ->
                val ring = rings.getJSONArray(j)
                require(ring.length() >= 4)
                List(ring.length()) { k ->
                    val coord = ring.getJSONArray(k)
                    val point = CarPoint(coord.getDouble(1), coord.getDouble(0))
                    require(point.lat in -90.0..90.0 && point.lon in -180.0..180.0)
                    point
                }.also { require(it.first() == it.last()) }
            }
        }
    }

    /** Speak only recognized structured values, never arbitrary bulletin text. */
    private fun details(params: JSONObject?): String {
        fun value(key: String) = params?.optJSONArray(key)?.optString(0).orEmpty().trim().uppercase()
        return buildList {
            if (value("tornadoDetection") == "OBSERVED") add("Tornado observed.")
            for (key in listOf("tornadoDamageThreat", "thunderstormDamageThreat", "flashFloodDamageThreat")) {
                val threat = value(key)
                if (threat in listOf("CONSIDERABLE", "DESTRUCTIVE", "CATASTROPHIC")) {
                    add("${threat.lowercase()} damage threat.")
                    break
                }
            }
            val wind = mph.matchEntire(value("maxWindGust"))?.groupValues?.get(1)?.toInt()
            if (wind != null && wind in 1..400) {
                add("Gusts up to $wind miles per hour.")
            }
            val hail = value("maxHailSize").toDoubleOrNull()
            if (hail != null && hail > 0 && hail <= 20) add("Hail up to $hail inches.")
        }.joinToString(" ")
    }
}
