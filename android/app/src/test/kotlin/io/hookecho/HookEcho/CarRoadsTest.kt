package io.hookecho.HookEcho

import org.junit.Assert.*
import org.junit.Test

class CarRoadsTest {
    @Test fun roadTileGridLinesUpWithRadarAndLoadsCenterFirst() {
        val visible = CarRoads.tiles(CarPoint(35.3331, -97.2778))
        val middle = visible.first()
        assertEquals("https://basemap.nationalmap.gov/arcgis/rest/services/USGSTopo/MapServer/tile/10/404/235", middle.url)
        assertTrue(-10828915.0 in middle.bounds.west..middle.bounds.east)
        assertTrue(4209241.0 in middle.bounds.south..middle.bounds.north)
        val east = visible.single { it.url.endsWith("/404/236") }
        val south = visible.single { it.url.endsWith("/405/235") }
        assertEquals(middle.bounds.east, east.bounds.west, 0.0001)
        assertEquals(middle.bounds.south, south.bounds.north, 0.0001)
    }

    @Test fun highLatitudeAndDateLineUseBoundedValidTiles() {
        val tiles = CarRoads.tiles(CarPoint(68.0, 179.99))
        assertTrue(tiles.size in 1..25)
        assertEquals(tiles.size, tiles.map { it.url }.distinct().size)
        assertTrue(tiles.any { it.url.endsWith("/0") })
        for (tile in tiles) {
            val (zoom, y, x) = tile.url.split('/').takeLast(3).map(String::toInt)
            assertTrue(x in 0 until (1 shl zoom))
            assertTrue(y in 0 until (1 shl zoom))
        }
    }
}
