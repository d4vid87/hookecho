package io.hookecho.HookEcho

import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import androidx.activity.result.contract.ActivityResultContracts
import androidx.appcompat.app.AppCompatActivity
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.ComposeView
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import org.json.JSONObject
import kotlin.concurrent.thread

class WatchPushActivity : AppCompatActivity() {
    private var status by mutableStateOf(JSONObject())
    private var busy by mutableStateOf(false)
    private var message by mutableStateOf("")
    private var verifying by mutableStateOf(false)
    private var allowed by mutableStateOf(false)
    private val permission = registerForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        if (granted) connectNative() else message = "Allow HookEcho notifications in Android settings to connect."
    }
    private val green = Color(0xFF39FF14)
    private val muted = Color(0xFFBCD0DE)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContentView(ComposeView(this).apply { setContent { Panel() } })
    }

    override fun onResume() {
        super.onResume()
        allowed = AlertService.warningChannelOpen(this)
        if (!busy && WatchPush.enabled(this)) request("status")
    }

    private fun connectNative() {
        if (Build.VERSION.SDK_INT >= 33 && checkSelfPermission(android.Manifest.permission.POST_NOTIFICATIONS)
            != android.content.pm.PackageManager.PERMISSION_GRANTED) {
            permission.launch(android.Manifest.permission.POST_NOTIFICATIONS)
            return
        }
        AlertService.createChannels(this)
        allowed = AlertService.warningChannelOpen(this)
        if (allowed) request("native") else AlertAlarm.openNotifications(this)
    }

    private fun request(action: String) {
        if (busy) return
        busy = true
        verifying = action == "native"
        message = ""
        thread(name = "watch-push") {
            val claim = if (action == "pair") WatchPush.nonce() else null
            val result = runCatching { WatchPush.call(applicationContext, action, claim) }
            runOnUiThread {
                if (isDestroyed || isFinishing) return@runOnUiThread
                busy = false
                verifying = false
                result.onSuccess {
                    status = it
                    if (action == "native" && it.optString("transport") == "fcm") {
                        message = "HookEcho received the Firebase check. Send a test to check the notification."
                    }
                    if (action == "test") message = "Test scheduled in 15 seconds. You can close HookEcho now."
                    if (action == "disconnect") message = "Disconnected. The server removed your areas."
                    if (claim != null) {
                        val link = Uri.parse(WatchPush.ORIGIN + "/#" + claim)
                        runCatching {
                            startActivity(Intent(Intent.ACTION_VIEW, link).setPackage("com.android.chrome"))
                        }.onFailure { message = "Install or enable Chrome to finish connecting." }
                    }
                }.onFailure {
                    message = when ((it as? WatchPush.Failure)?.status) {
                        400 -> "Check your areas. Up to 20 areas and 256 vertices per zone are supported."
                        403 -> "Connection expired. Reopen push settings to reconnect."
                        409 -> "This installation is already linked. Disconnect the previous installation first."
                        502, 503 -> "Push verification is unavailable. Try again later."
                        429 -> "Please wait a minute and try again."
                        else -> "Could not reach the push service. Check your connection and retry."
                    }
                }
            }
        }
    }

    @Composable
    private fun Panel() {
        val connected = status.optBoolean("connected")
        val pending = status.optBoolean("pending")
        val configured = remember { WatchPush.configured(applicationContext) }
        val native = status.optString("transport") == "fcm"
        val chrome = connected && !native
        val count = status.optInt("count")
        MaterialTheme(colorScheme = darkColorScheme(primary = green, onPrimary = Color.Black)) {
            Column(Modifier.fillMaxSize().background(Color.Black).systemBarsPadding()
                .verticalScroll(rememberScrollState()).padding(22.dp),
                verticalArrangement = Arrangement.spacedBy(14.dp)) {
                TextButton(onClick = { finish() }, contentPadding = PaddingValues(0.dp)) {
                    Text("‹   Places", fontSize = 17.sp)
                }
                Text("Push notifications", color = Color.White, fontWeight = FontWeight.Bold, fontSize = 28.sp)
                Text("NWS warnings and emergencies for your saved areas, even with HookEcho closed.", color = muted)
                Surface(shape = RoundedCornerShape(16.dp), color = Color(0xFF0B1510)) {
                    Column(Modifier.fillMaxWidth().padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Text(when {
                            verifying -> "Verifying Firebase delivery…"
                            busy -> "Contacting server…"
                            connected -> (if (native) "HookEcho" else "Chrome") + "  ·  $count saved " + if (count == 1) "area" else "areas"
                            pending -> "Finish in Chrome"
                            else -> "Not connected"
                        }, color = green, fontWeight = FontWeight.SemiBold, fontSize = 18.sp)
                        Text(when {
                            native && !allowed -> "Android is blocking HookEcho warnings. Check notification settings."
                            !connected && configured -> "Allow HookEcho notifications to receive warnings directly on this phone."
                            pending && !connected -> "Allow the HookEcho site in Chrome within five minutes, then return here."
                            !connected -> "Optional. Connect this phone, allow notifications in Chrome and look for a connection test."
                            count == 0 -> "Save a place in HookEcho to start monitoring."
                            status.optBoolean("partial") -> "Latest check incomplete. The server will retry."
                            status.optLong("checked") == 0L -> "Waiting for the first NWS check."
                            else -> "Last server check " + android.text.format.DateUtils.getRelativeTimeSpanString(
                                status.optLong("checked"), System.currentTimeMillis(), 1000L)
                        }, color = Color.White)
                    }
                }
                if (message.isNotEmpty()) Text(message, color = Color.White)
                if (configured && !native) {
                    if (chrome) Text("Switching replaces Chrome only after this phone receives a Firebase check.", color = muted)
                    Button(onClick = { connectNative() }, enabled = !busy,
                        modifier = Modifier.fillMaxWidth().heightIn(min = 52.dp), shape = RoundedCornerShape(12.dp)) {
                        Text(if (chrome) "Switch to HookEcho" else "Enable HookEcho push", fontSize = 16.sp)
                    }
                }
                if (configured && !allowed) {
                    TextButton(onClick = { AlertAlarm.openNotifications(this@WatchPushActivity) }) {
                        Text("Android notification settings")
                    }
                }
                if (connected || !configured) Button(onClick = { request(if (connected) "test" else "pair") },
                    enabled = !busy && (!native || allowed),
                    modifier = Modifier.fillMaxWidth().heightIn(min = 52.dp), shape = RoundedCornerShape(12.dp)) {
                    Text(if (connected) "Send push test" else "Connect Chrome", fontSize = 16.sp)
                }
                if (connected || pending) {
                    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
                        TextButton(onClick = { request("sync") }, enabled = !busy) { Text("Sync areas") }
                        TextButton(onClick = { request("disconnect") }, enabled = !busy) { Text("Disconnect") }
                    }
                }
                Text("Connecting shares all saved coordinates, radii and drawn zones with HookEcho on Cloudflare. Place names stay here. NWS receives one reference point per area for zone lookups. Up to 20 areas per phone.", color = muted, fontSize = 14.sp)
                Text("Disconnect to delete the subscription and areas from the server. If you uninstall, they expire within 90 days of the last sync.", color = muted, fontSize = 14.sp)
                if (configured) Text("Firebase delivers warnings through Google Play services. Android controls warning sounds. After a force-stop, reopen HookEcho to resume delivery.", color = muted, fontSize = 14.sp)
                Text("On-device checks can cause duplicates. Quiet hours only affect on-device checks. Delivery can be late or missed. Keep official alerts enabled.", color = muted, fontSize = 14.sp)
                if (chrome) {
                    TextButton(onClick = { request("pair") }, enabled = !busy) { Text("Reconnect Chrome") }
                }
            }
        }
    }
}
