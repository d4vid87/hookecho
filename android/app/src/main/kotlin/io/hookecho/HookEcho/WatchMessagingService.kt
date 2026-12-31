package io.hookecho.HookEcho

import android.app.Notification
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import com.google.firebase.messaging.FirebaseMessagingService
import com.google.firebase.messaging.RemoteMessage
import java.text.DateFormat
import java.util.Date

/** A saved-area index is meaningful only for the precise geometry revision that was checked. */
internal data class NativeAlert(val watch: Nws.Watch, val alert: Nws.Alert) {
    companion object {
        fun decode(data: Map<String, String>, places: List<Nws.Watch>, now: Long): NativeAlert? {
            if (data["kind"] != "warning" || (data["until"]?.toLongOrNull() ?: 0) <= now) return null
            if (data["revision"] != WatchPush.revision(places)) return null
            val expires = data["expires"]?.toLongOrNull()?.takeIf { it > now } ?: return null
            val place = places.getOrNull(data["place"]?.toIntOrNull() ?: return null) ?: return null
            val event = data["event"]?.takeIf { it.length <= 120 && (it.endsWith(" Warning") || it.endsWith(" Emergency")) }
                ?: return null
            val bulletin = data["bulletin"]?.takeIf { it.matches(Regex("[a-zA-Z0-9_.:-]{1,256}")) } ?: return null
            val change = when (val update = data["change"]) {
                "Increased damage threat", "Newly covered place", "Updated instructions" -> update
                else -> "NWS warning"
            }
            val expiry = DateFormat.getTimeInstance(DateFormat.SHORT).format(Date(expires))
            val tier = if (event.endsWith(" Emergency")) Nws.TIER_EMERGENCY else Nws.TIER_WARNING
            return NativeAlert(place, Nws.Alert(bulletin, event, "$change until $expiry. Tap to view radar.", tier))
        }
    }
}

class WatchMessagingService : FirebaseMessagingService() {
    override fun onNewToken(token: String) {
        if (WatchPush.nativeEnabled(this)) WatchPushSync.changed(this)
    }

    override fun onMessageReceived(message: RemoteMessage) {
        val data = message.data
        if (data["kind"] == "verify") {
            WatchPush.receiveProof(data)
            return
        }
        if (WatchPush.nativeEnabled(this)) display(this, data)
    }

    companion object {
        // Data-only FCM messages use the same channels and radar deep links in
        // foreground and background. Never start the local polling service here.
        internal fun display(context: Context, data: Map<String, String>): Boolean {
            val now = System.currentTimeMillis()
            if ((data["until"]?.toLongOrNull() ?: 0) <= now || !AlertService.canPostNotifications(context)) return false
            AlertService.createChannels(context)
            if (data["kind"] == "test") {
                if (!AlertService.warningChannelOpen(context)) return false
                val open = PendingIntent.getActivity(context, 7, Intent(context, WatchPushActivity::class.java),
                    PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
                val body = if (data["area"] == "true") "Test only. A simulated warning matched your watch area."
                    else "Test only. Save a watch area to receive NWS warnings."
                val notification = Notification.Builder(context, AlertService.CH_WARNING)
                    .setSmallIcon(android.R.drawable.ic_dialog_alert).setContentTitle("HookEcho · Push test")
                    .setContentText(body).setStyle(Notification.BigTextStyle().bigText(body))
                    .setContentIntent(open).setAutoCancel(true).setTimeoutAfter(120000).build()
                return runCatching {
                    context.getSystemService(NotificationManager::class.java).notify("native-push-test", 7, notification)
                }.isSuccess
            }
            val places = runCatching { Nws.watched(context.filesDir) }.getOrNull() ?: return false
            val match = NativeAlert.decode(data, places, now) ?: return false
            return AlertService.postNotification(context, match.watch, match.alert)
        }
    }
}
