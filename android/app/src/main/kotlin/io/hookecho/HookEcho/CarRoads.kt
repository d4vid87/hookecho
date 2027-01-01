package io.hookecho.HookEcho

import android.graphics.Bitmap
import android.os.SystemClock
import android.util.LruCache
import java.io.IOException
import kotlin.math.*

internal data class CarTile(val bounds: CarBounds, val bitmap: Bitmap)

/** USGS National Map. Keep only a bounded in-memory tile cache for this drive. */
internal class CarRoads {
    private val memory = LruCache<String, Bitmap>(64) // 16 MiB at 256² ARGB

    fun load(center: CarPoint): List<CarTile> {
        val deadline = SystemClock.elapsedRealtime() + 8_000
        val visible = tiles(center).mapNotNull { tile ->
            val bitmap = memory.get(tile.url) ?: try {
                val bytes = carBytes(tile.url, 262_144, deadline)
                carBitmap(bytes, 256, allowJpeg = true).also { memory.put(tile.url, it) }
            } catch (_: IOException) {
                return@mapNotNull null // Keep available roads even when one tile fails.
            }
            CarTile(tile.bounds, bitmap)
        }
        if (visible.isEmpty()) throw IOException("Road map unavailable")
        return visible
    }

    internal class Tile(z: Int, x: Int, y: Int, val bounds: CarBounds) {
        val url = "https://basemap.nationalmap.gov/arcgis/rest/services/USGSTopo/MapServer/tile/$z/$y/$x"
    }

    companion object {
        /** Web Mercator meters. Wrap XYZ at the date line but keep on-screen edges adjacent. */
        fun tiles(center: CarPoint): List<Tile> {
            val scale = cos(Math.toRadians(center.lat.coerceIn(-85.0, 85.0)))
            val half = CarMercator.HALF
            val zoom = floor(log2(2 * half * scale / 20_000)).toInt().coerceIn(7, 10)
            val count = 1 shl zoom
            val size = 2 * half / count
            val cx = (CarMercator.x(center.lon) + half) / size
            val cy = (half - CarMercator.y(center.lat)) / size
            val dx = 36_000 / (size * scale)
            val dy = 30_000 / (size * scale)
            return buildList {
                for (y in floor(cy - dy).toInt()..floor(cy + dy).toInt()) {
                    if (y !in 0 until count) continue
                    val north = half - y * size
                    for (x in floor(cx - dx).toInt()..floor(cx + dx).toInt()) {
                        val west = x * size - half
                        val bounds = CarBounds(west, north - size, west + size, north)
                        add(Tile(zoom, Math.floorMod(x, count), y, bounds))
                    }
                }
            }.sortedBy {
                hypot((it.bounds.west + half) / size + 0.5 - cx, (half - it.bounds.north) / size + 0.5 - cy)
            }
        }
    }
}
