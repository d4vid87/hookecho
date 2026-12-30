package io.hookecho.HookEcho

import android.content.Context
import androidx.work.Constraints
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.ExistingWorkPolicy
import androidx.work.NetworkType
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.Worker
import androidx.work.WorkerParameters
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest
import java.security.SecureRandom
import java.util.concurrent.TimeUnit

/** Only watch geometry crosses the network. The Android owner key never goes to Chrome. */
internal object WatchPush {
    const val ORIGIN = "https://hookecho-watch-push.davidmay87.workers.dev"
    private const val PREFS = "watch-push"
    private fun hex(bytes: ByteArray) = bytes.joinToString("") { "%02x".format(it) }
    fun nonce() = hex(ByteArray(32).also { SecureRandom().nextBytes(it) })
    fun hash(value: String) = hex(MessageDigest.getInstance("SHA-256").digest(value.toByteArray()))

    @Synchronized
    fun owner(context: Context): String {
        val file = File(context.noBackupFilesDir, "push-owner")
        if (!file.exists()) file.writeText(nonce())
        return file.readText().also { require(it.matches(Regex("[a-f0-9]{64}"))) }
    }

    fun encode(places: List<Nws.Watch>): JSONArray = JSONArray().apply {
        for (place in places) {
            put(if (place.ring != null) JSONObject().put("ring", place.ring)
            else JSONObject().put("lat", place.lat).put("lon", place.lon).put("radius", place.radiusMi))
        }
    }

    fun enabled(context: Context) = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        .getBoolean("sync", false) && File(context.noBackupFilesDir, "push-owner").isFile

    class Failure(val status: Int) : Exception("Push service returned $status")

    @Synchronized
    fun call(context: Context, action: String, claim: String? = null): JSONObject {
        // Recheck inside the same lock as Disconnect. A queued worker may
        // already have passed its first check before the user opted out.
        if (action == "sync" && !enabled(context)) return JSONObject()
        val body = JSONObject().put("owner", owner(context))
        if (claim != null) body.put("claimHash", hash(claim))
        if (action == "sync" || action == "pair") {
            body.put("areas", encode(Nws.watched(context.filesDir)))
        }
        val connection = URL("$ORIGIN/$action").openConnection() as HttpURLConnection
        return try {
            connection.requestMethod = "POST"
            connection.instanceFollowRedirects = false
            connection.doOutput = true
            connection.connectTimeout = 8000
            connection.readTimeout = 10000
            connection.setRequestProperty("Content-Type", "application/json")
            connection.outputStream.use { it.write(body.toString().toByteArray()) }
            if (connection.responseCode != 200) throw Failure(connection.responseCode)
            val result = JSONObject(connection.inputStream.bufferedReader().use { it.readText() })
            val sync = result.optBoolean("connected") || result.optBoolean("pending")
            if (sync != enabled(context)) {
                context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).edit().putBoolean("sync", sync).apply()
                WatchPushSync.schedule(context, sync)
            }
            result
        } finally {
            connection.disconnect()
        }
    }
}

/** Retry edits offline and refresh the device lease daily. Warning checks run on the server. */
class WatchPushSync(context: Context, params: WorkerParameters) : Worker(context, params) {
    override fun doWork(): Result {
        if (!WatchPush.enabled(applicationContext)) return Result.success()
        return try {
            WatchPush.call(applicationContext, "sync")
            Result.success()
        } catch (e: WatchPush.Failure) {
            if (e.status == 400 || e.status == 403) Result.failure() else Result.retry()
        } catch (_: Exception) { Result.retry() }
    }

    companion object {
        private val network = Constraints.Builder().setRequiredNetworkType(NetworkType.CONNECTED).build()
        fun changed(context: Context) {
            if (WatchPush.enabled(context)) WorkManager.getInstance(context).enqueueUniqueWork(
                "watch-push-edit", ExistingWorkPolicy.REPLACE,
                OneTimeWorkRequestBuilder<WatchPushSync>().setConstraints(network).build(),
            )
        }
        fun schedule(context: Context, enabled: Boolean) {
            val manager = WorkManager.getInstance(context)
            if (enabled) manager.enqueueUniquePeriodicWork(
                "watch-push-renew", ExistingPeriodicWorkPolicy.KEEP,
                PeriodicWorkRequestBuilder<WatchPushSync>(1, TimeUnit.DAYS).setConstraints(network).build(),
            ) else {
                manager.cancelUniqueWork("watch-push-renew")
                manager.cancelUniqueWork("watch-push-edit")
            }
        }
    }
}
