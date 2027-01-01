package io.hookecho.HookEcho

import android.Manifest
import android.app.*
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.location.Location
import android.location.LocationListener
import android.location.LocationManager
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.os.*
import java.util.concurrent.Executors
import kotlin.math.abs

/** One refresh in flight per source. Failure retains a labeled fallback, never fresh speech. */
internal class CarFeed<T> {
    private var closed = false
    private var busy = false
    private var started: Long? = null
    private var acceptedAt = 0L
    var failed = false
        private set
    var value: T? = null
        private set

    fun start(now: Long, moved: Boolean): Boolean {
        if (closed || busy) return false
        val interval = if (moved) 5_000 else if (failed) 30_000 else 60_000
        if (started?.let { now - it < interval } == true) return false
        started = now
        busy = true
        return true
    }

    fun complete(result: T?, now: Long) {
        if (closed || !busy) return
        busy = false
        failed = result == null || now - requireNotNull(started) > 30_000
        if (!failed) {
            acceptedAt = requireNotNull(started)
            value = result
        }
    }

    fun fresh(now: Long): T? = value?.takeIf { !failed && now - acceptedAt in 0..120_000 }
    fun close() {
        closed = true
        value = null
    }
}

private const val LOCATION_CHANNEL = "car_location"
private const val NOTIFICATION_REQUIRED = "Enable Android Auto location notifications."

internal fun canShowDriveNotification(enabled: Boolean, importance: Int?) =
    enabled && importance != null && importance > NotificationManager.IMPORTANCE_NONE

/** A non-restarting, user-started foreground service in HookEcho's car process. */
class CarDrive : Service(), LocationListener {
    private val main = Handler(Looper.getMainLooper())
    private val workers = Executors.newFixedThreadPool(3)
    private val fixes = CarFixes()
    private val radar by lazy { CarRadar(applicationContext) }
    private val roads = CarRoads()
    private val scans = CarFeed<CarScan>()
    private val tiles = CarFeed<List<CarTile>>()
    private val bulletins = CarFeed<CarBulletins>()
    private val evaluator = CarWarnings()
    private var speech: CarSpeech? = null
    private var heading: Double? = null
    private var muted = false
    private var dashboard: CarDashboard? = null
    private var ended = false
    private val gps get() = getSystemService(LocationManager::class.java)
    private val tick = object : Runnable {
        override fun run() {
            refresh()
            if (!ended) main.postDelayed(this, 5_000)
        }
    }

    override fun onBind(intent: Intent?) = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val screen = CarDashboard.current
        if (ended || screen == null || screen.sessionId != intent?.getStringExtra("session")) {
            if (dashboard == null) stopSelf()
            return START_NOT_STICKY
        }
        if (intent.action == "stop") {
            end()
        } else if (dashboard == null) {
            dashboard = screen
            screen.attach(this)
            try {
                val notice = notification(screen.sessionId)
                if (!notificationsEnabled()) {
                    end(NOTIFICATION_REQUIRED)
                    return START_NOT_STICKY
                }
                startForeground(4727, notice, ServiceInfo.FOREGROUND_SERVICE_TYPE_LOCATION)
                if (checkSelfPermission(Manifest.permission.ACCESS_FINE_LOCATION) != PackageManager.PERMISSION_GRANTED) {
                    end("Precise location required.")
                    return START_NOT_STICKY
                }
                gps.requestLocationUpdates(LocationManager.GPS_PROVIDER, 2_000L, 0f, this, Looper.getMainLooper())
                speech = CarSpeech(applicationContext)
                tick.run()
            } catch (_: SecurityException) {
                end("Location unavailable.")
            } catch (_: IllegalArgumentException) {
                end("GPS unsupported.")
            } catch (_: IllegalStateException) {
                end("Unable to start.")
            }
        }
        return START_NOT_STICKY
    }

    private fun notificationsEnabled(): Boolean {
        val manager = getSystemService(NotificationManager::class.java)
        return canShowDriveNotification(manager.areNotificationsEnabled(),
            manager.getNotificationChannel(LOCATION_CHANNEL)?.importance)
    }

    private fun notification(session: String): Notification {
        getSystemService(NotificationManager::class.java).createNotificationChannel(
            NotificationChannel(LOCATION_CHANNEL, "Android Auto location", NotificationManager.IMPORTANCE_LOW))
        val stop = PendingIntent.getService(this, 0,
            Intent(this, CarDrive::class.java).setAction("stop").putExtra("session", session),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
        return Notification.Builder(this, LOCATION_CHANNEL)
            .apply {
                if (Build.VERSION.SDK_INT >= 31) setForegroundServiceBehavior(Notification.FOREGROUND_SERVICE_IMMEDIATE)
            }
            .setSmallIcon(R.mipmap.ic_launcher)
            .setContentTitle("${getString(R.string.app_name)} · Android Auto")
            .setContentText("Using location for radar and nearby weather warnings")
            .setOngoing(true)
            .addAction(Notification.Action.Builder(null, "Stop", stop).build())
            .build()
    }

    override fun onLocationChanged(location: Location) {
        if (ended || !location.hasAccuracy()) return
        if (!fixes.accept(CarPoint(location.latitude, location.longitude), location.accuracy,
                location.elapsedRealtimeNanos / 1_000_000, SystemClock.elapsedRealtime())) return
        heading = location.bearing.toDouble().takeIf {
            location.hasBearing() && location.speed >= 2f &&
                (!location.hasBearingAccuracy() || location.bearingAccuracyDegrees <= 35f)
        }
        refresh()
    }

    override fun onProviderDisabled(provider: String) {
        fixes.clear(SystemClock.elapsedRealtime())
        heading = null
        refresh()
    }
    override fun onProviderEnabled(provider: String) = refresh()
    @Deprecated("Required on Android 10")
    override fun onStatusChanged(provider: String?, status: Int, extras: Bundle?) = Unit

    internal fun mute(value: Boolean) {
        muted = value
        if (muted) speech?.stop()
        refresh()
    }

    private fun <T> request(feed: CarFeed<T>, moved: Boolean = false, fetch: () -> T) {
        if (!feed.start(SystemClock.elapsedRealtime(), moved)) return
        workers.execute {
            val result = try { fetch() } catch (_: Exception) { null }
            main.post {
                if (!ended) {
                    feed.complete(result, SystemClock.elapsedRealtime())
                    refresh()
                }
            }
        }
    }

    internal fun refresh() {
        val screen = dashboard ?: return
        if (screen !== CarDashboard.current ||
            checkSelfPermission(Manifest.permission.ACCESS_FINE_LOCATION) != PackageManager.PERMISSION_GRANTED
        ) return end("Location stopped.")
        if (!notificationsEnabled()) return end(NOTIFICATION_REQUIRED)
        val elapsed = SystemClock.elapsedRealtime()
        val point = fixes.current(elapsed)
        if (!gps.isProviderEnabled(LocationManager.GPS_PROVIDER) || point == null) {
            speech?.stop()
            screen.show(CarFrame(if (gps.isLocationEnabled) "Waiting for GPS" else "GPS off", "Paused · No GPS"))
            return
        }
        val network = getSystemService(ConnectivityManager::class.java)
        val online = network.getNetworkCapabilities(network.activeNetwork)
            ?.hasCapability(NetworkCapabilities.NET_CAPABILITY_VALIDATED) == true
        val now = System.currentTimeMillis()
        val roadTiles = tiles.value.orEmpty()
        val scan = scans.value?.takeIf {
            now - it.timeMillis in 0..1_800_000 &&
                abs(CarMercator.x(point.lon) - (it.bounds.east + it.bounds.west) / 2) < it.bounds.width * 0.17 &&
                abs(CarMercator.y(point.lat) - (it.bounds.north + it.bounds.south) / 2) < it.bounds.height * 0.17
        }
        val wanted = CarRoads.tiles(point)
        val missingRoads = wanted.any { tile -> roadTiles.none { it.bounds == tile.bounds } }
        if (online) {
            request(scans, scan == null && !scans.failed) { radar.load(point, now) }
            request(tiles, missingRoads && !tiles.failed) { roads.load(point) }
            request(bulletins) { CarWarningFeed.load(now) }
        }
        val batch = bulletins.fresh(elapsed)?.takeIf { online }
        val active = batch?.warnings.orEmpty().filter { it.expiresMillis > now }
        val messages = evaluator.update(point, heading, active, now)
        val deadline = evaluator.speechDeadline
        if (batch == null || muted || deadline == null || deadline <= now) speech?.stop()
        else if (messages.isNotEmpty()) speech?.say(messages, deadline)
        val radarStatus = listOfNotNull(
            when {
                !online -> "Offline"
                scans.failed -> "Update failed"
                scan == null -> "Loading"
                else -> null
            },
            scan?.station, scanAge(scan?.timeMillis, now),
            if (missingRoads && (tiles.failed || roadTiles.isNotEmpty())) "Roads partial" else null,
        ).joinToString(" · ")
        val warningStatus = listOfNotNull(
            when {
                !online -> "Offline"
                batch == null && (bulletins.failed || bulletins.value != null) -> "Unavailable"
                batch == null -> "Checking"
                evaluator.status != null -> evaluator.status
                batch.partial -> null
                else -> "No mapped warnings here"
            },
            if (batch?.partial == true) "Partial coverage" else null,
            if (speech?.available == false) "Voice unavailable" else null,
        ).joinToString(" · ")
        screen.show(CarFrame(radarStatus, warningStatus, point, heading, roadTiles, scan, active))
    }

    internal fun end(reason: String = "Stopped.") {
        if (ended) return
        ended = true
        main.removeCallbacksAndMessages(null)
        gps.removeUpdates(this)
        workers.shutdownNow()
        scans.close()
        tiles.close()
        bulletins.close()
        speech?.close()
        speech = null
        dashboard?.stopped(reason)
        dashboard = null
        stopForeground(STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    override fun onDestroy() {
        end()
        super.onDestroy()
    }
}
