package io.hookecho.HookEcho

import android.content.Context
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import java.util.concurrent.Executors

internal fun carSpeechAttributes(): AudioAttributes = AudioAttributes.Builder()
    .setUsage(AudioAttributes.USAGE_NOTIFICATION_EVENT)
    .setContentType(AudioAttributes.CONTENT_TYPE_SPEECH)
    .build()

/** One car session. Local Piper inference and playback run off the main thread. */
internal class CarSpeech(context: Context) {
    private val app = context.applicationContext
    private val main = Handler(Looper.getMainLooper())
    private val audio = app.getSystemService(AudioManager::class.java)
    private val attributes = carSpeechAttributes()
    private val queue = CarSpeechQueue()
    private val playback = SpeechPlayback()
    private val worker = Executors.newSingleThreadExecutor()
    private var active: SpeechPlayback.Ticket? = null
    private var focus: AudioFocusRequest? = null
    var available: Boolean? = null
        private set

    init {
        worker.execute {
            val ready = runCatching { PiperVoice.prepareCar(app) }.isSuccess
            main.post {
                if (available == null) {
                    if (!ready) close() else {
                        available = true
                        playPending()
                    }
                }
            }
        }
        main.postDelayed({ if (available == null) close() }, 30_000)
    }

    fun say(messages: List<String>, expiresMillis: Long) {
        if (available == false) return
        val now = SystemClock.elapsedRealtime()
        queue.offer(messages, now, now + (expiresMillis - System.currentTimeMillis()))
        if (available == true) playPending()
    }

    private fun playPending() {
        val messages = queue.take(SystemClock.elapsedRealtime()) ?: return
        val deadline = queue.deadline
        stop()
        val ticket = playback.begin(0)
        val request = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN_TRANSIENT_MAY_DUCK)
            .setAudioAttributes(attributes)
            .setWillPauseWhenDucked(true)
            .setOnAudioFocusChangeListener({ change ->
                if (change < 0 && active === ticket) stop()
            }, main).build()
        val result = runCatching { audio?.requestAudioFocus(request) }.getOrNull()
        if (result != AudioManager.AUDIOFOCUS_REQUEST_GRANTED) return playback.stop()
        focus = request
        active = ticket
        worker.execute {
            val spoken = runCatching {
                PiperVoice.speakCarBlocking(app, messages, playback, ticket, attributes)
            }.getOrDefault(false)
            main.post {
                if (active === ticket) {
                    if (spoken) stop() else close()
                }
            }
        }
        // A hung engine must not leave other apps ducked indefinitely.
        val remaining = deadline - SystemClock.elapsedRealtime()
        main.postDelayed({ if (active === ticket) stop() }, remaining.coerceIn(0L, 30_000L))
    }

    fun stop() {
        queue.clear()
        active = null
        playback.stop()
        focus?.let { runCatching { audio?.abandonAudioFocusRequest(it) } }
        focus = null
    }

    fun close() {
        stop()
        available = false
        main.removeCallbacksAndMessages(null)
        worker.shutdownNow()
    }
}

/** Keep a single short-lived batch while the bundled model loads. */
internal class CarSpeechQueue {
    private var pending: List<String>? = null
    private var queuedAt = 0L
    var deadline = Long.MAX_VALUE
        private set

    fun offer(messages: List<String>, now: Long, expires: Long = Long.MAX_VALUE) {
        val notices = messages.map(String::trim).filter(String::isNotEmpty).distinct()
        if (notices.isEmpty()) return
        pending = notices
        queuedAt = now
        deadline = expires
    }

    fun take(now: Long): List<String>? = pending.also { clear() }?.takeIf {
        now < deadline && now - queuedAt in 0..10_000L
    }

    fun clear() { pending = null }
}
