package io.hookecho.HookEcho

import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.sin

internal data class CarWarning(
    val polygons: List<List<List<CarPoint>>>, // GeoJSON polygons, each with outer ring and any holes
    val event: String,
    val expiresMillis: Long,
    val key: String = event,
    val impact: Int = 0,
    val details: String = "",
)

internal data class CarBulletins(val warnings: List<CarWarning>, val partial: Boolean)

/** One ledger per car session. Never store coordinates or persist announcements. */
internal class CarWarnings {
    private enum class Contact { INSIDE, AHEAD, OUTSIDE }
    private data class Heard(val inside: Boolean, val impact: Int, val expires: Long)
    private val heard = mutableMapOf<String, Heard>()
    // Playback and model warmup can outlast a bulletin. Retain just the keys,
    // contact type and earliest expiration for the last batch sent to the voice.
    private var speaking = emptyMap<String, Contact>()
    var speechDeadline: Long? = null
        private set
    var status: String? = null
        private set

    fun update(position: CarPoint, heading: Double?, warnings: List<CarWarning>, nowMillis: Long): List<String> {
        status = null
        heard.values.removeAll { it.expires <= nowMillis }
        val course = Course(position, heading?.takeIf { it.isFinite() })
        val relevant = mutableMapOf<String, Contact>()
        val announced = mutableMapOf<String, Contact>()
        var deadline = Long.MAX_VALUE
        val messages = warnings.mapNotNull { warning ->
            if (warning.expiresMillis <= nowMillis) return@mapNotNull null
            val old = heard[warning.key]
            // A continued bulletin may extend the validity of an already announced event.
            if (old != null && old.expires != warning.expiresMillis) {
                heard[warning.key] = old.copy(expires = warning.expiresMillis)
            }
            val contact = course.contact(warning)
            if (contact == Contact.OUTSIDE) return@mapNotNull null
            relevant[warning.key] = contact
            val inside = contact == Contact.INSIDE
            if (status == null) status = warning.event + if (inside) " here" else " ahead"
            val upgrade = old != null && old.impact < warning.impact
            if (old != null && !upgrade && (!inside || old.inside)) return@mapNotNull null
            announced[warning.key] = contact
            deadline = minOf(deadline, warning.expiresMillis)
            heard[warning.key] = Heard(inside || old?.inside == true,
                maxOf(old?.impact ?: 0, warning.impact), warning.expiresMillis)
            buildString {
                if (upgrade) append("Warning upgraded. ")
                if (inside) append("You are inside a ${warning.event} area.")
                else append("${warning.event} within a mile ahead.")
                if (warning.details.isNotEmpty()) append(" ${warning.details}")
            }
        }
        if (announced.isNotEmpty()) {
            speaking = announced
            speechDeadline = deadline
        } else if (speaking.any { (key, contact) -> relevant[key] != contact }) {
            speaking = emptyMap()
            speechDeadline = null
        }
        return messages
    }

    /**
     * Cast a ray along the heading in local miles. Odd crossings mean inside, including
     * holes by parity. An outside fix only approaches if an edge actually crosses the
     * next mile, even when a thin polygon ends before that mile. No route is assumed.
     */
    private class Course(val origin: CarPoint, val heading: Double?) {
        private val east = sin(Math.toRadians(heading ?: 0.0))
        private val north = cos(Math.toRadians(heading ?: 0.0))
        private val milesPerDegree = 69.172 * cos(Math.toRadians(origin.lat))

        fun contact(warning: CarWarning): Contact {
            var ahead = false
            for (polygon in warning.polygons) {
                var inside = false
                for (ring in polygon) {
                    var offset = 0.0
                    var previousAlong = 0.0
                    var previousAcross = 0.0
                    for ((i, point) in ring.withIndex()) {
                        // Unwrap adjacent longitudes so a dateline edge stays short.
                        offset += Math.IEEEremainder(point.lon - origin.lon - offset, 360.0)
                        val x = offset * milesPerDegree
                        val y = (point.lat - origin.lat) * 69.0
                        val along = x * east + y * north
                        val across = x * north - y * east
                        // The ray could be parallel to an edge through the fix. Count
                        // a boundary fix as inside, just like Nws.geometryTouches.
                        if (i > 0 && along * previousAlong + across * previousAcross <= 0 &&
                            abs(along * previousAcross - across * previousAlong) < 1e-9
                        ) return Contact.INSIDE
                        if (i > 0 && (across > 0) != (previousAcross > 0)) {
                            val distance = along + (previousAlong - along) * across / (across - previousAcross)
                            if (distance >= 0) {
                                inside = !inside
                                if (heading != null && distance <= 1.0) ahead = true
                            }
                        }
                        previousAlong = along
                        previousAcross = across
                    }
                }
                if (inside) return Contact.INSIDE
            }
            return if (ahead) Contact.AHEAD else Contact.OUTSIDE
        }
    }
}
