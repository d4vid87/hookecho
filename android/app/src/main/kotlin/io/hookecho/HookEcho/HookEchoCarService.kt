package io.hookecho.HookEcho

import android.content.Context
import android.content.Intent
import android.content.res.Configuration
import android.graphics.Rect
import android.view.Surface
import androidx.car.app.*
import androidx.car.app.model.*
import androidx.car.app.navigation.model.MapWithContentTemplate
import androidx.car.app.validation.HostValidator
import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.LifecycleOwner
import java.util.UUID

internal fun projectedHostValidator(context: Context): HostValidator = HostValidator.Builder(context)
    .addAllowedHosts(R.array.android_auto_hosts)
    .build()

class HookEchoCarService : CarAppService() {
    override fun createHostValidator(): HostValidator = projectedHostValidator(this)

    override fun onCreateSession(sessionInfo: SessionInfo): Session = HookEchoSession()
}

internal class HookEchoSession : Session() {
    private var dashboard: CarDashboard? = null

    override fun onCreateScreen(intent: Intent): Screen = CarDashboard(carContext).also {
        dashboard = it
        lifecycle.addObserver(it)
    }

    override fun onCarConfigurationChanged(newConfiguration: Configuration) {
        dashboard?.drive?.refresh()
    }
}

internal data class CarFrame(
    val radarStatus: String,
    val warningStatus: String,
    val point: CarPoint? = null,
    val heading: Double? = null,
    val roads: List<CarTile> = emptyList(),
    val radar: CarScan? = null,
    val warnings: List<CarWarning> = emptyList(),
)

internal class CarDashboard(context: CarContext) : Screen(context), SurfaceCallback, DefaultLifecycleObserver {
    companion object {
        // Only a host-validated, living Session can receive consent. Main thread in :car.
        var current: CarDashboard? = null
            private set
    }

    val sessionId = UUID.randomUUID().toString()
    var drive: CarDrive? = null
        private set
    private var frame: CarFrame? = null
    private var surface: Surface? = null
    private val visible = Rect()
    private var density = 1f
    private var muted = false
    private val setupPrompt =
        "While parked, hold the ${context.getString(R.string.app_name)} icon on your phone and choose Android Auto."
    private var prompt = setupPrompt

    override fun onCreate(owner: LifecycleOwner) {
        current?.disconnect()
        current = this
        carContext.getCarService(AppManager::class.java).setSurfaceCallback(this)
    }

    override fun onDestroy(owner: LifecycleOwner) = disconnect()

    private fun disconnect() {
        if (current === this) current = null
        drive?.end()
        surface?.release()
        surface = null
        frame = null
    }

    fun attach(service: CarDrive) {
        drive = service
        muted = false
        invalidate()
    }

    fun stopped(reason: String) {
        drive = null
        frame = null
        prompt = "$reason $setupPrompt"
        if (current === this) {
            draw()
            invalidate()
        }
    }

    fun show(next: CarFrame) {
        val previous = frame
        frame = next
        if (previous?.radarStatus != next.radarStatus || previous.warningStatus != next.warningStatus) {
            invalidate()
        }
        draw()
    }

    override fun onGetTemplate(): Template {
        if (drive == null) return MessageTemplate.Builder(prompt)
            .setHeader(Header.Builder().setTitle(carContext.getString(R.string.app_name)).build()).build()
        return mapTemplate(frame?.radarStatus ?: "Waiting for GPS", frame?.warningStatus ?: "Waiting for GPS")
    }

    internal fun mapTemplate(radar: String, warnings: String): MapWithContentTemplate {
        val pane = Pane.Builder()
            .addRow(Row.Builder().setTitle("Radar").addText(radar).build())
            .addRow(Row.Builder().setTitle("Warnings").addText(warnings).build())
            .addAction(Action.Builder().setTitle(if (muted) "Unmute" else "Mute")
                .setOnClickListener {
                    muted = !muted
                    drive?.mute(muted)
                    invalidate()
                }.build())
            .addAction(Action.Builder().setTitle("Stop").setOnClickListener { drive?.end() }.build())
            .build()
        return MapWithContentTemplate.Builder().setContentTemplate(PaneTemplate.Builder(pane).build()).build()
    }

    override fun onSurfaceAvailable(surfaceContainer: SurfaceContainer) {
        val next = surfaceContainer.surface
        if (surface !== next) surface?.release()
        surface = next
        visible.setEmpty()
        density = (surfaceContainer.dpi / 160f).coerceIn(0.75f, 4f)
        draw()
    }

    override fun onVisibleAreaChanged(visibleArea: Rect) {
        visible.set(visibleArea)
        draw()
    }

    override fun onSurfaceDestroyed(surfaceContainer: SurfaceContainer) {
        surface?.release()
        surface = null
    }

    private fun draw() {
        val target = surface?.takeIf { it.isValid } ?: return
        // A head unit can detach between the validity check and lock/post.
        try {
            val canvas = target.lockCanvas(null)
            try {
                val area = Rect(0, 0, canvas.width, canvas.height)
                if (!visible.isEmpty && !area.intersect(visible)) return
                val state = frame
                if (state?.point == null) {
                    canvas.drawColor(if (carContext.isDarkMode) 0xff152331.toInt() else 0xffe4eced.toInt())
                } else {
                    CarMap.draw(canvas, area, density, carContext.isDarkMode, state.point, state.heading,
                        state.roads, state.radar, state.warnings)
                }
            } finally {
                target.unlockCanvasAndPost(canvas)
            }
        } catch (_: IllegalArgumentException) {
            // Invalidated by the host. onSurfaceAvailable supplies the replacement.
        } catch (_: Surface.OutOfResourcesException) {
            // Try again on the next fix.
        }
    }
}
