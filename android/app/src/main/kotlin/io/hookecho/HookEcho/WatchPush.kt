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
import com.google.android.gms.tasks.Tasks
import com.google.firebase.FirebaseApp
import com.google.firebase.messaging.FirebaseMessaging
import java.util.concurrent.CompletableFuture
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest
import java.security.SecureRandom
import java.util.concurrent.TimeUnit

/** Place names stay local. Only the push service receives the Android owner key. */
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

    fun revision(places: List<Nws.Watch>) = hash(encode(places).toString())

    fun configured(context: Context) = FirebaseApp.getApps(context).any { it.name == FirebaseApp.DEFAULT_APP_NAME }

    fun nativeEnabled(context: Context) = enabled(context) &&
        context.getSharedPreferences(PREFS, Context.MODE_PRIVATE).getBoolean("native", false)

    private class Verification(val request: String = nonce(), val proof: CompletableFuture<String> = CompletableFuture())
    @Volatile private var pending: Verification? = null

    // The receiver must be able to finish a challenge while call() holds the enrollment lock.
    fun receiveProof(data: Map<String, String>) {
        val current = pending ?: return
        val proof = data["proof"] ?: return
        if (data["request"] == current.request && proof.matches(Regex("[a-f0-9]{64}"))) current.proof.complete(proof)
    }

    class Failure(val status: Int) : Exception("Push service returned $status")

    @Synchronized
    fun call(context: Context, action: String, claim: String? = null): JSONObject {
        // A queued edit can already have passed its first check when the user disconnects.
        if (action == "sync" && !enabled(context)) return JSONObject()
        val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
        val wasNative = nativeEnabled(context)
        val body = JSONObject().put("owner", owner(context))
        if (claim != null) body.put("claimHash", hash(claim))
        var operation = action
        var tokenHash: String? = null
        if (action == "native" || (action == "sync" && wasNative && configured(context))) {
            val token = Tasks.await(FirebaseMessaging.getInstance().token, 20, TimeUnit.SECONDS)
            tokenHash = hash(token)
            if (action == "native" || tokenHash != prefs.getString("tokenHash", null)) {
                val verification = Verification()
                pending = verification
                try {
                    body.put("token", token).put("request", verification.request)
                    post("native", body)
                    body.put("proof", verification.proof.get(35, TimeUnit.SECONDS))
                    operation = "activate"
                } finally { pending = null }
            }
        }
        if (operation == "sync" || operation == "pair" || operation == "activate") {
            val areas = encode(Nws.watched(context.filesDir))
            body.put("areas", areas).put("revision", hash(areas.toString()))
        }
        val result = post(operation, body)
        val sync = result.optBoolean("connected") || result.optBoolean("pending")
        val native = result.optString("transport") == "fcm"
        val scheduleChanged = sync != enabled(context)
        val edit = prefs.edit().putBoolean("sync", sync).putBoolean("native", native)
        if (native && tokenHash != null) edit.putString("tokenHash", tokenHash)
        if (!native) edit.remove("tokenHash")
        edit.apply()
        if (scheduleChanged) WatchPushSync.schedule(context, sync)
        if (wasNative && !native && configured(context)) FirebaseMessaging.getInstance().deleteToken()
        return result
    }

    private fun post(action: String, body: JSONObject): JSONObject {
        val connection = URL("$ORIGIN/$action").openConnection() as HttpURLConnection
        return try {
            connection.requestMethod = "POST"
            connection.instanceFollowRedirects = false
            connection.doOutput = true
            connection.connectTimeout = 8000
            connection.readTimeout = 18000
            connection.setRequestProperty("Content-Type", "application/json")
            connection.outputStream.use { it.write(body.toString().toByteArray()) }
            if (connection.responseCode != 200) throw Failure(connection.responseCode)
            JSONObject(connection.inputStream.bufferedReader().use { it.readText() })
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
