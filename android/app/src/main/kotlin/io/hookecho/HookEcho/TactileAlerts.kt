package io.hookecho.HookEcho

import android.app.Activity
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.content.Context
import android.content.Intent
import android.provider.Settings
import android.widget.Toast
import org.json.JSONObject

/** The same Android channels deliver foreground, background and preview notifications. */
internal object TactileAlerts {
    private const val NEW_WARNING = "tactile_warning"
    private const val ESCALATION = "tactile_escalation"
    private const val WARNING_HISTORY = "tactile_warning_history"
    private const val HISTORY_CAP = 200

    private fun channelId(escalation: Boolean) = if (escalation) ESCALATION else NEW_WARNING

    private fun createChannels(manager: NotificationManager) {
        if (manager.getNotificationChannel(NEW_WARNING) == null) {
            manager.createNotificationChannel(
                NotificationChannel(NEW_WARNING, "Vibration · New warnings", NotificationManager.IMPORTANCE_HIGH)
                    .apply {
                        setSound(null, null)
                        vibrationPattern = longArrayOf(0, 170, 120, 170)
                    }
            )
        }
        if (manager.getNotificationChannel(ESCALATION) == null) {
            manager.createNotificationChannel(
                NotificationChannel(ESCALATION, "Vibration · Warning escalations", NotificationManager.IMPORTANCE_HIGH)
                    .apply {
                        setSound(null, null)
                        vibrationPattern = longArrayOf(0, 350, 150, 350, 150, 350)
                    }
            )
        }
    }

    @JvmStatic
    fun requestPermission(context: Context) {
        createChannels(context.getSystemService(NotificationManager::class.java))
        AlertService.requestNotificationPermission(context)
    }

    @JvmStatic
    fun openSettings(context: Context, escalation: Boolean) {
        createChannels(context.getSystemService(NotificationManager::class.java))
        context.startActivity(Intent(Settings.ACTION_CHANNEL_NOTIFICATION_SETTINGS)
            .putExtra(Settings.EXTRA_APP_PACKAGE, context.packageName)
            .putExtra(Settings.EXTRA_CHANNEL_ID, channelId(escalation))
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    }

    @JvmStatic
    fun preview(context: Context, escalation: Boolean) {
        if (context !is Activity) return
        context.runOnUiThread {
            val manager = context.getSystemService(NotificationManager::class.java)
            createChannels(manager)
            val id = channelId(escalation)
            val channel = manager.getNotificationChannel(id)
            val posted = AlertService.canPostNotifications(context) && channel != null &&
                channel.importance != NotificationManager.IMPORTANCE_NONE && runCatching {
                    val label = if (escalation) "Escalation · Three longer pulses by default"
                        else "New warning · Two short pulses by default"
                    manager.notify("tactile_preview", if (escalation) 2 else 1, Notification.Builder(context, id)
                        .setSmallIcon(android.R.drawable.ic_menu_info_details)
                        .setContentTitle("HookEcho vibration preview")
                        .setContentText(label)
                        .setTimeoutAfter(8_000L)
                        .build())
                }.isSuccess
            val message = when {
                !posted -> "Enable this notification in Android settings to preview it."
                channel?.shouldVibrate() == false -> "Vibration is off for this Android channel."
                else -> null
            }
            if (message != null) Toast.makeText(context, message, Toast.LENGTH_LONG).show()
        }
    }

    @JvmStatic
    fun postWarning(
        context: Context, eventKey: String, event: String, headline: String, place: String,
        lon: Double, lat: Double, impact: Int, previouslyObserved: Boolean,
    ) {
        val watched = Nws.Watch(place, lat, lon, emptyList())
        val warning = Nws.Alert(eventKey, event, headline, Nws.TIER_WARNING, eventKey, impact)
        deliver(context, watched, warning, AlertService.canPostNotifications(context), previouslyObserved)
    }

    @Synchronized
    fun deliver(
        context: Context,
        watch: Nws.Watch,
        warning: Nws.Alert,
        eligible: Boolean,
        previouslyObserved: Boolean = false,
        alreadyPosted: Boolean = false,
    ): Boolean {
        val preferences = context.getSharedPreferences(WARNING_HISTORY, Context.MODE_PRIVATE)
        val saved = preferences.getString("seen", "{}").orEmpty()
        val seen = runCatching { JSONObject(saved) }.getOrElse { JSONObject() }
        // Share delivery with the legacy bulletin-ID ledger when the user switches modes.
        AlertPoller.deliverTactileWarning(seen, warning.eventKey, warning.impact,
            eligible || alreadyPosted, previouslyObserved) {
            if (alreadyPosted) return@deliverTactileWarning true
            createChannels(context.getSystemService(NotificationManager::class.java))
            AlertService.postNotification(context, watch, warning, channelId(it), escalation = it)
        }
        val covered = seen.optJSONArray(warning.eventKey)?.let {
            it.optBoolean(2) && it.optInt(0) >= warning.impact
        } ?: false
        while (seen.length() > HISTORY_CAP) seen.remove(seen.keys().next())
        val updated = seen.toString()
        if (updated != saved) preferences.edit().putString("seen", updated).apply()
        return covered
    }
}
