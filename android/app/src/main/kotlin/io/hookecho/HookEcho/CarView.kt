package io.hookecho.HookEcho

import kotlin.math.*

internal data class CarPoint(val lat: Double, val lon: Double)

internal data class CarBounds(val west: Double, val south: Double, val east: Double, val north: Double) {
    val width get() = east - west
    val height get() = north - south
}

/** NOAA WMS and XYZ road tiles both use EPSG:3857. */
internal object CarMercator {
    const val HALF = 20037508.342789244
    fun x(lon: Double) = lon * HALF / 180
    fun y(lat: Double) = HALF / PI * asinh(tan(Math.toRadians(lat.coerceIn(-85.051129, 85.051129))))
}

internal class CarView(center: CarPoint, private val cx: Double, private val cy: Double, width: Double) {
    private val scale = width * cos(Math.toRadians(center.lat)) / 62_000
    private val originX = CarMercator.x(center.lon)
    private val originY = CarMercator.y(center.lat)
    fun x(meters: Double) = cx + (meters - originX) * scale
    fun y(meters: Double) = cy - (meters - originY) * scale
}

/** Monotonic Android fix times, independent of wall-clock adjustments. */
internal class CarFixes {
    private var time = -1L
    private var point: CarPoint? = null

    fun clear(now: Long) {
        time = now
        point = null
    }

    fun accept(next: CarPoint, accuracy: Float, timestamp: Long, now: Long): Boolean {
        if (timestamp <= time || now - timestamp !in 0..30_000 ||
            accuracy !in 0f..100f || next.lat !in -85.0..85.0 || next.lon !in -180.0..180.0
        ) return false
        time = timestamp
        point = next
        return true
    }

    fun current(now: Long) = point?.takeIf { now - time in 0..30_000 }
}

internal fun scanAge(time: Long?, now: Long): String {
    if (time == null) return "No radar"
    if (time > now) return "Time unknown"
    val minutes = (now - time) / 60_000
    return if (minutes >= 15) "Stale · $minutes min" else "$minutes min ago"
}
