package io.hookecho.HookEcho

import ai.onnxruntime.OnnxTensor
import ai.onnxruntime.OrtEnvironment
import ai.onnxruntime.OrtSession
import android.content.Context
import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioTrack
import android.os.SystemClock
import org.json.JSONObject
import java.io.File
import java.nio.FloatBuffer
import java.nio.LongBuffer
import java.util.concurrent.PriorityBlockingQueue
import java.util.concurrent.atomic.AtomicLong
import java.util.concurrent.atomic.AtomicBoolean

/** Offline en_US-amy-medium synthesis shared by foreground and background alerts. */
object PiperVoice {
    private val playback = SpeechPlayback()
    private val submissions = Any()
    private val environment by lazy { OrtEnvironment.getEnvironment() }
    private var session: OrtSession? = null
    private val sequence = AtomicLong()
    private data class Job(
        val context: Context,
        val text: String,
        val priority: Int,
        val order: Long,
        val ticket: SpeechPlayback.Ticket,
    ) : Comparable<Job> {
        override fun compareTo(other: Job): Int =
            compareValuesBy(this, other, { -it.priority }, { it.order })
    }
    private val jobs = PriorityBlockingQueue<Job>()
    init { System.loadLibrary("hookecho_phonemize") }
    init {
        Thread({
            while (true) {
                val job = jobs.take()
                speakBlocking(job.context, job.text, job.ticket)
            }
        }, "hookecho-piper").apply { isDaemon = true; start() }
    }
    @JvmStatic private external fun nativePhonemes(text: String, dataPath: String): String
    // Explicit Unit keeps the JNI signature ()V, even when no track is playing.
    @JvmStatic fun stop(): Unit {
        synchronized(submissions) {
            jobs.clear()
            playback.stop()
        }
    }

    @JvmStatic fun enqueue(context: Context, text: String, priority: Int) {
        synchronized(submissions) {
            if (priority >= Nws.TIER_EMERGENCY) {
                jobs.removeIf { it.priority < priority }
                playback.interruptBelow(priority)
            }
            jobs.put(Job(context.applicationContext, text, priority, sequence.getAndIncrement(), playback.begin(priority)))
        }
    }

    @JvmStatic fun speakBlocking(context: Context, text: String): Boolean {
        val ticket = synchronized(submissions) { playback.begin(0) }
        return speakBlocking(context, text, ticket)
    }

    private fun speakBlocking(context: Context, text: String, ticket: SpeechPlayback.Ticket): Boolean =
        playback.run(ticket) {
            render(context, File(context.filesDir, "piper-amy"), text, playback, ticket, null)
        }

    // The phone and :car run in different processes. Never read another process's partial copy.
    private fun carDirectory(context: Context) = File(context.noBackupFilesDir, "piper-amy-car")

    internal fun prepareCar(context: Context) {
        val dir = carDirectory(context)
        installAssets(context, dir)
        model(dir)
    }

    internal fun speakCarBlocking(
        context: Context, messages: List<String>, gate: SpeechPlayback,
        ticket: SpeechPlayback.Ticket, attributes: AudioAttributes,
    ): Boolean = gate.run(ticket) {
        // Bound each inference to one warning and check cancellation between warnings.
        messages.all { gate.isCurrent(ticket) && render(context, carDirectory(context), it, gate, ticket, attributes) }
    }

    @Synchronized private fun model(dir: File): OrtSession =
        session ?: environment.createSession(File(dir, "en_US-amy-medium.onnx").path).also { session = it }

    private fun render(
        context: Context, dir: File, text: String, playback: SpeechPlayback,
        ticket: SpeechPlayback.Ticket, attributes: AudioAttributes?,
    ): Boolean = runCatching {
        installAssets(context, dir)
        if (!playback.isCurrent(ticket)) return@runCatching false
        val config = JSONObject(File(dir, "en_US-amy-medium.onnx.json").readText())
        val ids = phonemeIds(nativePhonemes(text, File(dir, "espeak-ng-data").path), config)
        val voice = model(dir)
        if (!playback.isCurrent(ticket)) return@runCatching false
        OnnxTensor.createTensor(environment, LongBuffer.wrap(ids), longArrayOf(1, ids.size.toLong())).use { input ->
            OnnxTensor.createTensor(environment, LongBuffer.wrap(longArrayOf(ids.size.toLong())), longArrayOf(1)).use { lengths ->
                OnnxTensor.createTensor(environment, FloatBuffer.wrap(floatArrayOf(0.667f, 1.0f, 0.8f)), longArrayOf(3)).use { scales ->
                    voice.run(mapOf("input" to input, "input_lengths" to lengths, "scales" to scales)).use { output ->
                        play((output[0] as OnnxTensor).floatBuffer, config.getJSONObject("audio").getInt("sample_rate"),
                            playback, ticket, attributes)
                    }
                }
            }
        }
    }.getOrDefault(false)

    private fun phonemeIds(phonemes: String, config: JSONObject): LongArray {
        val map = config.getJSONObject("phoneme_id_map")
        val out = arrayListOf(1L)
        phonemes.codePoints().forEach { cp ->
            val values = map.optJSONArray(String(Character.toChars(cp))) ?: return@forEach
            repeat(values.length()) { out += values.getLong(it); out += 0L }
        }
        out += 2L
        return out.toLongArray()
    }

    @Synchronized private fun installAssets(context: Context, dir: File) {
        val required = listOf("en_US-amy-medium.onnx", "en_US-amy-medium.onnx.json") +
            listOf("phontab", "phondata", "phonindex", "intonations", "en_dict").map { "espeak-ng-data/$it" }
        if (required.all { File(dir, it).let { file -> file.isFile && file.length() > 0 } }) return
        fun copy(asset: String, target: File) {
            val children = context.assets.list(asset).orEmpty()
            if (children.isEmpty()) {
                target.parentFile?.mkdirs()
                context.assets.open(asset).use { src -> target.outputStream().use(src::copyTo) }
            } else children.forEach { copy("$asset/$it", File(target, it)) }
        }
        copy("piper", dir)
    }

    private fun play(
        samples: FloatBuffer, sampleRate: Int, playback: SpeechPlayback,
        ticket: SpeechPlayback.Ticket, attributes: AudioAttributes?,
    ): Boolean {
        if (!playback.isCurrent(ticket)) return false
        val pcm = ShortArray(samples.remaining()) { (samples.get().coerceIn(-1f, 1f) * 32767).toInt().toShort() }
        val track = AudioTrack.Builder()
            .setAudioAttributes(attributes ?: AudioAttributes.Builder()
                .setUsage(AudioAttributes.USAGE_ASSISTANCE_ACCESSIBILITY).build())
            .setAudioFormat(AudioFormat.Builder().setEncoding(AudioFormat.ENCODING_PCM_16BIT).setSampleRate(sampleRate).setChannelMask(AudioFormat.CHANNEL_OUT_MONO).build())
            .setBufferSizeInBytes(pcm.size * 2).setTransferMode(AudioTrack.MODE_STATIC).build()
        val deadline = SystemClock.elapsedRealtime() + (pcm.size * 1000L / sampleRate) + 2_000L
        val output = object : SpeechPlayback.Output {
            private val closed = AtomicBoolean()
            override fun start() = track.play()
            override fun isPlaying(): Boolean = track.playbackHeadPosition < pcm.size && SystemClock.elapsedRealtime() < deadline
            override fun close() {
                if (closed.compareAndSet(false, true)) {
                    runCatching { track.pause() }
                    runCatching { track.flush() }
                    track.release()
                }
            }
        }
        try {
            if (track.write(pcm, 0, pcm.size) != pcm.size) return false
            if (!playback.publish(ticket, output)) return false
            while (playback.isPlaying(ticket, output)) Thread.sleep(25)
            return playback.isCurrent(ticket)
        } finally {
            playback.finish(output)
        }
    }
}
