package io.hookecho.HookEcho

import android.Manifest.permission.*
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import android.widget.Toast
import androidx.activity.result.contract.ActivityResultContracts
import androidx.appcompat.app.AlertDialog
import androidx.appcompat.app.AppCompatActivity

/** The launcher shortcut brings a phone activity to the foreground before location starts.
 * Launching an intent alone cannot opt in, even if the app already has GPS permission. */
class CarSetupActivity : AppCompatActivity() {
    private var sessionId: String? = null
    private val access = registerForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) {
        if (canStart()) startDrive() else {
            val reason = "Allow precise location and notifications for this drive."
            CarDashboard.current?.takeIf { it.sessionId == sessionId && it.drive == null }?.stopped(reason)
            message(reason)
        }
    }

    private fun canStart() = checkSelfPermission(ACCESS_FINE_LOCATION) == PackageManager.PERMISSION_GRANTED &&
        (Build.VERSION.SDK_INT < 33 || checkSelfPermission(POST_NOTIFICATIONS) == PackageManager.PERMISSION_GRANTED)

    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        val appName = getString(R.string.app_name)
        val screen = CarDashboard.current
        sessionId = state?.getString("session") ?: screen?.sessionId
        if (screen == null || sessionId != screen.sessionId) {
            message("Open $appName on your Android Auto display first. Then use this shortcut while parked.")
            return
        }
        val running = screen.drive != null
        val dialog = AlertDialog.Builder(this)
            .setTitle(if (running) "Android Auto is active" else "Start Android Auto radar?")
            .setMessage(if (running) "Stop location, radar and spoken warnings for this drive?"
                else "$appName uses precise GPS for radar and spoken warnings, even with your phone locked. " +
                    "NOAA and USGS requests reveal the general area. Maps stay in memory for this drive. " +
                    "No trip history is saved.\n\nTracking ends when you disconnect or tap Stop. " +
                    "Warnings can be delayed or missing. Always follow official alerts.")
            .setNegativeButton("Cancel") { _, _ -> finish() }
            .setOnCancelListener { finish() }
            .setPositiveButton(if (running) "Stop" else "Start drive") { _, _ ->
                if (running) {
                    screen.drive?.end()
                    finish()
                } else if (canStart()) startDrive()
                else access.launch(buildList {
                    add(ACCESS_COARSE_LOCATION)
                    add(ACCESS_FINE_LOCATION)
                    if (Build.VERSION.SDK_INT >= 33) add(POST_NOTIFICATIONS)
                }.toTypedArray())
            }.show()
        dialog.getButton(AlertDialog.BUTTON_POSITIVE).filterTouchesWhenObscured = true
    }

    override fun onSaveInstanceState(outState: Bundle) {
        outState.putString("session", sessionId)
        super.onSaveInstanceState(outState)
    }

    private fun startDrive() {
        val screen = CarDashboard.current
        if (screen == null || screen.sessionId != sessionId) return message("Android Auto disconnected.")
        if (screen.drive == null) {
            try {
                // We are visible here. The service promotes itself immediately after rechecking
                // the session, or exits without a foreground-service timeout on disconnect.
                startService(Intent(this, CarDrive::class.java).putExtra("session", sessionId))
            } catch (_: RuntimeException) {
                screen.stopped("Unable to start.")
                return message("Could not start GPS. Reopen this shortcut while parked.")
            }
        }
        finish()
    }

    private fun message(text: String) {
        Toast.makeText(this, text, Toast.LENGTH_LONG).show()
        finish()
    }
}
