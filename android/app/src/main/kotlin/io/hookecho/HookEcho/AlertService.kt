package io.hookecho.HookEcho

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.os.IBinder
import android.os.PowerManager

/**
 * Watches the user's saved markers for NWS alerts while the app is closed.
 *
 * * The watch list comes from settings.json. Point requests include zone-only alerts and
 * a shared snapshot supplies polygons for radius intersection. The foreground service
 * and recovery worker share the same polling and notification history.
 *
 * [AlertAlarm] is an additional recovery path when this service is stopped. Android can defer
 * both alarms and WorkManager in idle modes; neither promises a warning-delivery deadline.
 */
class AlertService : Service() {
    @Volatile private var running = false

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (running) return START_STICKY
        running = true
        createChannels(this)
        startForeground(FOREGROUND_ID, statusNotification())
        Thread { pollLoop() }.start()
        return START_STICKY
    }

    override fun onDestroy() {
        running = false
        super.onDestroy()
    }

    override fun onTimeout(startId: Int, fgsType: Int) {
        // Android 15 limits dataSync foreground-service time while the app is backgrounded.
        // Stop promptly when its allowance expires; leaving the service alive crashes the app.
        // The user's enabled setting and the worker/alarm recovery schedules remain intact.
        running = false
        stopSelf()
    }

    private fun pollLoop() {
        while (running) {
            // Wake lock only around the network pass: holding it across the sleep would keep the
            // CPU up for five minutes to do a second of work.
            val wl = getSystemService(PowerManager::class.java)
                .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "hookecho:alerts")
            val result = try {
                wl.acquire(60_000L)
                pollOnce(this) { running && isEnabled(this) }
            } finally {
                if (wl.isHeld) wl.release()
            }
            if (!running || result == null) break
            AlertAlarm.markPolled(this, result)
            // Tighten the cadence while something is actually warned at a watched point. Battery
            // saver stretches the calm case only: once a warning is up, the user has bigger
            // problems than battery, and the tight loop is the whole reason this service exists.
            val waitMs = when {
                result.hot -> 60_000L
                batterySaver(this) -> 900_000L
                else -> 300_000L
            }
            var slept = 0L
            while (running && slept < waitMs) {
                Thread.sleep(5_000L.coerceAtMost(waitMs - slept))
                slept += 5_000L
            }
        }
    }

    private fun statusNotification(): Notification =
        Notification.Builder(this, CH_STATUS)
            .setSmallIcon(android.R.drawable.ic_menu_compass)
            .setContentTitle("HookEcho is watching your locations")
            .setContentText("Checking for weather warnings in the background")
            .setOngoing(true)
            .build()

    companion object {
        internal const val REQUEST_NOTIFICATION_PERMISSION = 1
        private const val FOREGROUND_ID = 1
        private const val PREVIEW_ID = 2
        private const val KEY_REQUESTED = "requested"
        private const val KEY_WATCHES = "include_watches"
        private const val CH_STATUS = "status"
        private const val CH_WATCH = "watch"
        // Versioned id: a channel's vibration is fixed at creation and the OS ignores later
        // edits, so correcting it means a new channel. The old one is deleted in
        // [createChannels] rather than left behind as a second "Warnings" row in settings.
        internal const val CH_WARNING = "warning_v2"
        private const val CH_WARNING_OLD = "warning"
        private const val CH_EMERGENCY = "emergency"
        private const val PREFS = "alerts"
        private const val KEY_SEEN = "seen"
        private const val KEY_ENABLED = "enabled"
        private const val KEY_SAVER = "battery_saver"
        private const val KEY_REQUEST_COVERAGE = "request_coverage"
        private const val KEY_NEXT_REQUEST = "next_request"

        /** Newest-last, so trimming from the front drops the oldest IDs. */
        private const val SEEN_CAP = 200

        private val poller = AlertPoller()

        private fun prefs(context: Context) =
            context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

        /** Whether the user's switch is on — survives process death, unlike the service itself. */
        @JvmStatic
        fun isEnabled(context: Context): Boolean = prefs(context).getBoolean(KEY_ENABLED, false)

        /**
         * Already-notified alert IDs. Memory-only dedup re-notified everything the first time the
         * process was recreated, which for a long-lived warning is a duplicate every few minutes.
         */
        private fun loadSeen(context: Context): LinkedHashSet<String> =
            LinkedHashSet(prefs(context).getString(KEY_SEEN, "").orEmpty().split("\n").filter { it.isNotEmpty() })

        private fun saveSeen(context: Context, seen: LinkedHashSet<String>) {
            while (seen.size > SEEN_CAP) seen.remove(seen.first())
            prefs(context).edit().putString(KEY_SEEN, seen.joinToString("\n")).apply()
        }

        /**
         * One poll pass over every watched point: notify what is new, return whether anything at
         * warning tier or above is active (the service uses it to tighten its cadence).
         *
         * Shared by the service and [AlertWorker] so there is exactly one poll path.
         */
        internal fun pollOnce(
            context: Context,
            shouldContinue: () -> Boolean = { true },
        ): AlertPoller.Result? {
            val watched = runCatching { Nws.watched(context.filesDir) }.getOrElse {
                return AlertPoller.Result(failedRequests = 1, error = "Couldn't read saved locations")
                    .also { AlertWidget.render(context, it) }
            }
            val enabled = isEnabled(context)
            val quiet = Nws.inQuietHours(
                context.filesDir,
                java.util.Calendar.getInstance().get(java.util.Calendar.HOUR_OF_DAY),
            )
            val canNotify = enabled && canPostNotifications(context)
            val tactileThreshold = Nws.tactileThreshold(context.filesDir)
            val coverage = Nws.coverageKey(watched)
            val watches = includeWatches(context)
            val key = "$enabled:$quiet:$canNotify:$tactileThreshold:$watches:$coverage"
            val result = poller.run(key, shouldContinue) {
                // Loading, notification decisions and persistence are one coordinated pass.
                val preferences = prefs(context)
                val startAt = if (preferences.getString(KEY_REQUEST_COVERAGE, null) == coverage)
                    preferences.getInt(KEY_NEXT_REQUEST, 0) else 0
                val seen = loadSeen(context)
                val before = seen.size
                try {
                    AlertPoller.collect(
                        watched, System.nanoTime() + AlertPoller.BUDGET_NANOS, shouldContinue,
                        onAlert = { watch, alert, speak ->
                            if (!enabled || !isEnabled(context) || !shouldContinue()) return@collect
                            if (!AlertPoller.matchesTier(alert.tier, includeWatches(context))) return@collect
                            if (tactileThreshold != null && alert.tier >= Nws.TIER_WARNING) {
                                val eligible = canNotify && alert.impact >= tactileThreshold &&
                                    (!quiet || alert.impact >= 2)
                                if (TactileAlerts.deliver(context, watch, alert, eligible,
                                        alreadyPosted = alert.id in seen)) {
                                    seen.add(alert.id)
                                }
                            } else if (canNotify) {
                                val delivered = AlertPoller.deliverIfNew(seen, alert, quiet) {
                                    postNotification(context, watch, alert)
                                }
                                if (delivered && speak && !MainActivity.foreground &&
                                    Nws.speechEnabled(context.filesDir)
                                ) {
                                    PiperVoice.enqueue(context,
                                        "${alert.event} for ${watch.name}. ${alert.headline}", alert.tier)
                                }
                            }
                        },
                        startAt = startAt,
                    ).also { pass ->
                        if (!pass.cancelled) {
                            val edit = preferences.edit()
                            if (pass.nextRequest == 0) edit.remove(KEY_REQUEST_COVERAGE).remove(KEY_NEXT_REQUEST)
                            else edit.putString(KEY_REQUEST_COVERAGE, coverage).putInt(KEY_NEXT_REQUEST, pass.nextRequest)
                            edit.apply()
                        }
                    }
                } finally {
                    if (seen.size != before) saveSeen(context, seen)
                }
            }
            if (result != null && !result.cancelled) {
                AlertWidget.render(context, result)
            }
            return result
        }

        internal fun canPostNotifications(context: Context) =
            (Build.VERSION.SDK_INT < 33 || context.checkSelfPermission(
                android.Manifest.permission.POST_NOTIFICATIONS,
            ) == PackageManager.PERMISSION_GRANTED) && manager(context).areNotificationsEnabled()

        internal fun postNotification(
            context: Context,
            m: Nws.Watch,
            a: Nws.Alert,
            tactileChannel: String? = null,
            escalation: Boolean = false,
        ): Boolean {
            if (!canPostNotifications(context)) return false
            val channel = tactileChannel ?: when (a.tier) {
                Nws.TIER_EMERGENCY -> CH_EMERGENCY
                Nws.TIER_WARNING -> CH_WARNING
                else -> CH_WATCH
            }
            val manager = manager(context)
            val channelSettings = manager.getNotificationChannel(channel) ?: return false
            if (channelSettings.importance == NotificationManager.IMPORTANCE_NONE) return false

            // Deep-link back to the watched point. The site field is left empty: the app keeps
            // whichever radar it was on and just flies the camera there.
            val goto = Nws.gotoPoint(m.lon, m.lat)
            val notificationId = if (tactileChannel == null) a.id else a.eventKey
            val intent = Intent(context, MainActivity::class.java)
                .setFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
                .putExtra(MainActivity.EXTRA_GOTO, goto)
            if (tactileChannel != null) intent.identifier = "tactile:$notificationId"
            val pending = PendingIntent.getActivity(
                context, notificationId.hashCode(), intent,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
            )
            val eventTitle = if (escalation) "Escalation · ${a.event}" else a.event
            val n = Notification.Builder(context, channel)
                .setSmallIcon(android.R.drawable.ic_dialog_alert)
                .setContentTitle(if (m.name.isBlank()) eventTitle else "$eventTitle — ${m.name}")
                .setContentText(a.headline)
                .setStyle(Notification.BigTextStyle().bigText(a.headline))
                .setContentIntent(pending)
                .setAutoCancel(true)
            if (tactileChannel != null) {
                // If Android hides private details on the lock screen, the alert type remains
                // readable without exposing the name or location of the watched place.
                n.setVisibility(Notification.VISIBILITY_PRIVATE)
                    .setPublicVersion(Notification.Builder(context, channel)
                        .setSmallIcon(android.R.drawable.ic_dialog_alert)
                        .setContentTitle(eventTitle)
                        .setContentText("Open HookEcho for warning details")
                        .build())
            }
            return try {
                val tag = if (tactileChannel == null) null else "tactile:$notificationId"
                manager.notify(tag, notificationId.hashCode(), n.build())
                true
            } catch (_: SecurityException) {
                // Permission may have changed since the check above.
                false
            }
        }

        private fun manager(context: Context) = context.getSystemService(NotificationManager::class.java)

        /** One channel per tier so the user can silence watches without silencing warnings. */
        @JvmStatic
        fun createChannels(context: Context) {
            val m = manager(context)
            m.createNotificationChannel(
                NotificationChannel(CH_STATUS, "Background watch", NotificationManager.IMPORTANCE_LOW)
            )
            m.createNotificationChannel(
                NotificationChannel(CH_WATCH, "Watches", NotificationManager.IMPORTANCE_DEFAULT)
            )
            m.deleteNotificationChannel(CH_WARNING_OLD)
            m.createNotificationChannel(
                NotificationChannel(CH_WARNING, "Warnings", NotificationManager.IMPORTANCE_HIGH)
                    // IMPORTANCE_HIGH does not imply vibration, which is how a tornado warning
                    // arrived silent-to-the-wrist: `mVibrationEnabled=false` on the device. This
                    // is also the whole Wear story — a bridged notification buzzes the watch on
                    // the phone channel's terms, so the watch needed nothing of its own.
                    .apply { enableVibration(true) }
            )
            m.createNotificationChannel(
                NotificationChannel(CH_EMERGENCY, "Emergencies", NotificationManager.IMPORTANCE_HIGH)
                    .apply { enableVibration(true); setBypassDnd(true) }
            )
        }

        /** Whether the user asked for the relaxed polling schedule (see `Settings::battery_saver`). */
        @JvmStatic
        fun batterySaver(context: Context): Boolean = prefs(context).getBoolean(KEY_SAVER, false)

        /**
         * Battery saver, pushed from the in-app switch over JNI. Re-arms the alarm so the new
         * cadence starts now rather than after one more poll on the old one.
         */
        @JvmStatic
        fun setBatterySaver(context: Context, on: Boolean) {
            prefs(context).edit().putBoolean(KEY_SAVER, on).apply()
            if (isEnabled(context)) AlertAlarm.arm(context)
        }

        // Preserve the old all-tier behavior for existing subscribers. New opt-ins
        // start with warnings and emergencies only.
        internal fun includeWatches(context: Context) =
            prefs(context).getBoolean(KEY_WATCHES, isEnabled(context))

        internal fun toggleWatches(context: Context) {
            val watches = !includeWatches(context)
            prefs(context).edit().putBoolean(KEY_WATCHES, watches).apply()
            if (watches && isEnabled(context)) AlertWorker.enqueueNow(context)
        }

        internal fun warningChannelOpen(context: Context) = canPostNotifications(context) &&
            manager(context).getNotificationChannel(CH_WARNING)?.importance != NotificationManager.IMPORTANCE_NONE

        internal fun preview(context: Context) {
            if (!isEnabled(context) || !warningChannelOpen(context)) return
            createChannels(context)
            val preview = Notification.Builder(context, CH_WARNING)
                .setSmallIcon(android.R.drawable.ic_dialog_info)
                .setContentTitle("HookEcho • Test notification")
                .setContentText("This is a test of warning notifications.")
                .setTimeoutAfter(60_000L)
                .setAutoCancel(true)
                .build()
            runCatching { manager(context).notify("preview", PREVIEW_ID, preview) }
        }

        private fun requested(context: Context) = prefs(context).getBoolean(KEY_REQUESTED, isEnabled(context))

        // The runtime prompt belongs only to an explicit user action, never startup or import.
        @JvmStatic
        fun setEnabled(context: Context, enabled: Boolean) {
            restoreEnabled(context, enabled)
            if (enabled) requestNotificationPermission(context) { requested(context) }
        }

        // Android can also grant or revoke permission from system settings.
        internal fun refreshPermission(context: Context) {
            if (requested(context) && canPostNotifications(context) != isEnabled(context)) {
                restoreEnabled(context, true)
            }
        }

        @JvmStatic
        @Synchronized
        fun restoreEnabled(context: Context, requested: Boolean) {
            val previous = isEnabled(context)
            if (!requested && !previous && !requested(context)) return
            val enabled = requested && canPostNotifications(context)
            prefs(context).edit()
                .putBoolean(KEY_WATCHES, includeWatches(context))
                .putBoolean(KEY_REQUESTED, requested)
                .putBoolean(KEY_ENABLED, enabled)
                .apply()
            val intent = Intent(context, AlertService::class.java)
            if (enabled) {
                if (!previous) AlertAlarm.resetCoverage(context)
                createChannels(context)
                AlertWorker.enqueue(context)
                AlertAlarm.arm(context)
                // Android may refuse a foreground service start. Keep the scheduled
                // checks and request an immediate worker pass in that case.
                try {
                    context.startForegroundService(intent)
                } catch (_: IllegalStateException) {
                    AlertWorker.enqueueNow(context)
                }
            } else if (previous) {
                context.stopService(intent)
                manager(context).cancel("preview", PREVIEW_ID)
                AlertWorker.cancel(context)
                AlertAlarm.cancel(context)
            }
        }

        internal fun requestNotificationPermission(context: Context, stillEnabled: () -> Boolean = { true }) {
            if (Build.VERSION.SDK_INT < 33 || context !is android.app.Activity) return
            val permission = android.Manifest.permission.POST_NOTIFICATIONS
            context.runOnUiThread {
                if (stillEnabled() && !context.isFinishing && !context.isDestroyed &&
                    context.checkSelfPermission(permission) != PackageManager.PERMISSION_GRANTED
                ) {
                    context.requestPermissions(arrayOf(permission), REQUEST_NOTIFICATION_PERMISSION)
                }
            }
        }
    }
}
