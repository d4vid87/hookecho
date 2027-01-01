package io.hookecho.HookEcho

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.os.SystemClock
import org.json.JSONArray
import org.xml.sax.Attributes
import org.xml.sax.InputSource
import org.xml.sax.helpers.DefaultHandler
import java.io.ByteArrayOutputStream
import java.io.IOException
import java.io.StringReader
import java.net.HttpURLConnection
import java.net.URL
import java.time.Instant
import javax.xml.parsers.SAXParserFactory
import kotlin.math.*

internal data class CarScan(
    val station: String,
    val timeMillis: Long,
    val bounds: CarBounds,
    val bitmap: Bitmap,
)

/** One single-site NOAA super-resolution reflectivity scan. Called serially off the UI thread. */
internal class CarRadar(context: Context) {
    private val sites by lazy {
        context.assets.open("nexrad-sites.json").bufferedReader().use { JSONArray(it.readText()) }
    }
    private var previous: CarScan? = null

    fun load(center: CarPoint, nowMillis: Long): CarScan {
        val bounds = region(center)
        val deadline = SystemClock.elapsedRealtime() + 12_000
        var failure: IOException? = null
        for (station in nearbySites(center, sites)) {
            val id = station.lowercase()
            val url = "$BASE/$id/${id}_sr_bref/ows?service=WMS&version=1.3.0&request=GetCapabilities"
            try {
                val observed = scanTime(carBytes(url, 128_000, deadline).decodeToString(), nowMillis)
                previous?.let {
                    if (it.station == station && it.timeMillis == observed && it.bounds == bounds) return it
                }
                val png = carBytes(mapUrl(id, bounds, observed), 5_000_000, deadline)
                val image = carBitmap(png, SIZE, mutable = true)
                val pixels = IntArray(SIZE * SIZE)
                image.getPixels(pixels, 0, SIZE, 0, 0, SIZE, SIZE)
                for (i in pixels.indices) pixels[i] = mapPixel(pixels[i])
                image.setPixels(pixels, 0, SIZE, 0, 0, SIZE, SIZE)
                return CarScan(station, observed, bounds, image).also { previous = it }
            } catch (e: IOException) {
                failure = e // Try a second site if the nearest is offline or too old.
            }
        }
        throw failure ?: IOException("Outside NEXRAD coverage")
    }

    companion object {
        private const val BASE = "https://opengeo.ncep.noaa.gov/geoserver"
        private const val SIZE = 1024

        // The low end of NOAA's sr_bref palette is muted tan through slate blue.
        // Fade this clutter once per scan without dropping echoes or dimming high-end whites.
        fun mapPixel(pixel: Int): Int {
            val r = pixel shr 16 and 255
            val g = pixel shr 8 and 255
            val b = pixel and 255
            if (g > r + 32 || maxOf(r, g, b) >= 225 || maxOf(r, g, b) - minOf(r, g, b) > 96) return pixel
            val alpha = (pixel ushr 24) / if (b > r + 45) 4 else 10
            return (alpha shl 24) or (pixel and 0xffffff)
        }

        // Haversine is monotonic in distance. Limit the search to neighbors within 230 km.
        fun nearbySites(center: CarPoint, sites: JSONArray): List<String> {
            val radius = sin(230.0 / (2 * 6371.0)).pow(2)
            val lat = Math.toRadians(center.lat)
            return (0 until sites.length()).mapNotNull { i ->
                val site = sites.getJSONObject(i)
                if (site.optString("network") != "nexrad") return@mapNotNull null
                val other = Math.toRadians(site.getDouble("lat"))
                val delta = Math.toRadians(site.getDouble("lon") - center.lon)
                val distance = sin((lat - other) / 2).pow(2) +
                    cos(lat) * cos(other) * sin(delta / 2).pow(2)
                if (distance <= radius) site.getString("id") to distance else null
            }.sortedBy { it.second }.take(2).map { it.first }
        }

        // The capabilities URL is layer-specific. Pin GetMap to this time even across an update.
        fun scanTime(xml: String, nowMillis: Long): Long {
            if (xml.contains("<!DOCTYPE")) throw IOException("Unexpected WMS declaration")
            var latest: String? = null
            val handler = object : DefaultHandler() {
                override fun startElement(uri: String, local: String, name: String, attrs: Attributes) {
                    if (local == "Dimension" && attrs.getValue("name") == "time") {
                        latest = attrs.getValue("default")
                    }
                }
            }
            val time = try {
                val factory = SAXParserFactory.newInstance().apply { isNamespaceAware = true }
                factory.newSAXParser().parse(InputSource(StringReader(xml)), handler)
                Instant.parse(latest ?: throw IOException("Missing scan time")).toEpochMilli()
            } catch (e: Exception) {
                throw IOException("Invalid WMS scan time", e)
            }
            if (time !in (nowMillis - 15 * 60_000)..nowMillis) throw IOException("Scan outside live window")
            return time
        }

        // Snap to a ~10 km grid. Small GPS movements reuse the same map, and NOAA receives
        // a regional bounding box rather than a precise vehicle position.
        fun region(center: CarPoint): CarBounds {
            val step = round(10_000 / cos(Math.toRadians(round(center.lat))))
            val x = round(CarMercator.x(center.lon) / step) * step
            val y = round(CarMercator.y(center.lat) / step) * step
            val radius = 5 * step
            return CarBounds(x - radius, y - radius, x + radius, y + radius)
        }

        fun mapUrl(id: String, b: CarBounds, timeMillis: Long): String =
            "$BASE/$id/ows?service=WMS&version=1.3.0&request=GetMap&layers=${id}_sr_bref" +
                "&styles=&format=image/png&transparent=true&crs=EPSG:3857&width=$SIZE&height=$SIZE" +
                "&bbox=${b.west},${b.south},${b.east},${b.north}&time=${Instant.ofEpochMilli(timeMillis)}"
    }
}

/** Bound both downloaded and decoded sizes. GeoServer can return XML errors with HTTP 200. */
internal fun carBitmap(bytes: ByteArray, size: Int, mutable: Boolean = false, allowJpeg: Boolean = false): Bitmap {
    val options = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options)
    val validFormat = options.outMimeType == "image/png" || (allowJpeg && options.outMimeType == "image/jpeg")
    if (options.outWidth != size || options.outHeight != size || !validFormat) {
        throw IOException("Unexpected map image")
    }
    options.inJustDecodeBounds = false
    options.inMutable = mutable
    return BitmapFactory.decodeByteArray(bytes, 0, bytes.size, options) ?: throw IOException("Unreadable map")
}

internal fun carBytes(url: String, limit: Int, deadline: Long): ByteArray {
    fun remaining(): Int {
        val ms = deadline - SystemClock.elapsedRealtime()
        if (Thread.currentThread().isInterrupted || ms <= 0) throw IOException("Map request stopped")
        return min(ms, 4_000L).toInt()
    }

    val connection = URL(url).openConnection() as HttpURLConnection
    try {
        connection.connectTimeout = remaining()
        connection.readTimeout = remaining()
        connection.useCaches = false
        connection.instanceFollowRedirects = false
        connection.setRequestProperty("User-Agent", "HookEcho-AndroidAuto/1.0 (+https://hookecho.io)")
        if (connection.responseCode != 200 || connection.contentLengthLong > limit) {
            throw IOException("Map request failed")
        }
        return connection.inputStream.use { input ->
            val bytes = ByteArrayOutputStream()
            val buffer = ByteArray(16_384)
            while (true) {
                remaining()
                val count = input.read(buffer)
                if (count < 0) break
                if (bytes.size() + count > limit) throw IOException("Map response too large")
                bytes.write(buffer, 0, count)
            }
            bytes.toByteArray()
        }
    } finally {
        connection.disconnect()
    }
}
