package io.hookecho.HookEcho

import org.json.JSONArray
import org.junit.Assert.*
import org.junit.Test
import java.io.IOException

class CarRadarTest {
    @Test fun keepStrongReturnsVisibleOverRoadsAndFadeWeakEchoes() {
        // Samples from the NOAA sr_bref legend, including the high-end white and purple.
        for (rgb in listOf(0x8d817f, 0xd2d4b4, 0x6376a8, 0x4460a0)) {
            val pixel = CarRadar.mapPixel(rgb or -0x1000000)
            assertTrue(pixel ushr 24 in 1..88)
            assertEquals(rgb, pixel and 0xffffff)
        }
        for (rgb in listOf(0x0ed514, 0x0e6109, 0xffe101, 0xa21011, 0xfffdff, 0xab00fc)) {
            assertEquals(rgb or -0x1000000, CarRadar.mapPixel(rgb or -0x1000000))
        }
        assertEquals(0, CarRadar.mapPixel(0))
    }

    private val norman = CarPoint(35.3331, -97.2778)

    @Test fun nearbySitesFilterUnsupportedNetworksAndAllowFallback() {
        val sites = JSONArray("""
            [
                {"network":"nexrad","id":"KFWS","lat":32.573,"lon":-97.303},
                {"network":"tdwr","id":"TOKC","lat":35.3331,"lon":-97.2778},
                {"network":"nexrad","id":"KLBB","lat":33.654,"lon":-101.814},
                {"network":"nexrad","id":"KTLX","lat":35.33,"lon":-97.28},
                {"network":"nexrad","id":"KVNX","lat":36.74,"lon":-98.13}
            ]
        """)
        assertEquals(listOf("KTLX", "KVNX"), CarRadar.nearbySites(norman, sites))
        assertTrue(CarRadar.nearbySites(CarPoint(51.2, 0.2), sites).isEmpty())
    }

    @Test fun usesObservationTimeFromWmsInsteadOfRetrievalTime() {
        fun capability(time: String) = """
            <WMS_Capabilities xmlns="http://www.opengis.net/wms">
                <Layer>
                    <Dimension name="elevation" default="100"/>
                    <Dimension units="ISO8601" default="$time" name="time">
                        2027-01-01T16:07:04.000Z,2027-01-01T16:14:07.000Z
                    </Dimension>
                </Layer>
            </WMS_Capabilities>
        """
        val now = 1798820107000L
        val observed = CarRadar.scanTime(capability("2027-01-01T16:14:07Z"), now)
        assertEquals(1798820047000L, observed)
        for (bad in listOf("broken", "2027-01-01T16:20:00Z", "2027-01-01T15:00:00Z")) {
            assertThrows(IOException::class.java) { CarRadar.scanTime(capability(bad), now) }
        }
        assertThrows(IOException::class.java) { CarRadar.scanTime("<Layer/>", now) }
    }

    @Test fun mapPinsObservationAndSnappedWebMercatorExtent() {
        val bounds = CarRadar.region(norman)
        assertEquals(bounds, CarRadar.region(CarPoint(35.3332, -97.2779)))
        assertTrue(-10828915.0 in bounds.west..bounds.east)
        assertTrue(4209241.0 in bounds.south..bounds.north)
        assertTrue(bounds.width in 120000.0..145000.0)
        assertEquals(bounds.width, bounds.height, 0.01)
        val url = CarRadar.mapUrl("ktlx", bounds, 1798820047000L)
        assertTrue(url.contains("layers=ktlx_sr_bref"))
        assertTrue(url.contains("crs=EPSG:3857"))
        assertTrue(url.contains("bbox=${bounds.west},${bounds.south},${bounds.east},${bounds.north}"))
        assertTrue(url.contains("time=2027-01-01T16:14:07Z"))
    }
}
