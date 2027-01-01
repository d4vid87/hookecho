package io.hookecho.HookEcho

import android.graphics.*
import kotlin.math.max
import kotlin.math.min

/** All overlays share the same north-up projection. The host owns the panel and controls. */
internal object CarMap {
    // Only transform the basemap. Dark-mode changes require no network access.
    private val night = ColorMatrixColorFilter(floatArrayOf(
        -0.23f, -0.55f, -0.08f, 0f, 223f,
        -0.24f, -0.57f, -0.09f, 0f, 241f,
        -0.25f, -0.58f, -0.09f, 0f, 255f,
        0f, 0f, 0f, 1f, 0f,
    ))

    fun draw(
        canvas: Canvas, area: Rect, density: Float, dark: Boolean, center: CarPoint, heading: Double?,
        roads: List<CarTile>, radar: CarScan?, warnings: List<CarWarning>,
    ) {
        canvas.drawColor(if (dark) 0xff142432.toInt() else 0xffe5ebee.toInt())
        val cx = area.exactCenterX()
        val cy = area.exactCenterY()
        val width = max(area.width().toDouble(), area.height() * 1.25)
        val view = CarView(center, cx.toDouble(), cy.toDouble(), width)
        val paint = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
        fun tile(bitmap: Bitmap, bounds: CarBounds) {
            val rect = RectF(view.x(bounds.west).toFloat(), view.y(bounds.north).toFloat(),
                view.x(bounds.east).toFloat(), view.y(bounds.south).toFloat())
            canvas.drawBitmap(bitmap, null, rect, paint)
        }
        if (dark) paint.colorFilter = night
        roads.forEach { tile(it.bitmap, it.bounds) }
        paint.colorFilter = null
        radar?.let {
            // Preserve dark lettering by day and bright lettering at night beneath heavy returns.
            paint.blendMode = if (dark) BlendMode.SCREEN else BlendMode.MULTIPLY
            paint.alpha = 180
            tile(it.bitmap, it.bounds)
            paint.blendMode = BlendMode.SRC_OVER
            paint.alpha = 255
        }

        // Preserve holes and place the highest priority outlines on top.
        for (warning in warnings.asReversed()) {
            val color = when (warning.event) {
                "Tornado Warning" -> 0xffff394e.toInt()
                "Flash Flood Warning", "Flood Warning" -> 0xff10daba.toInt()
                else -> 0xffffbc27.toInt()
            }
            for (polygon in warning.polygons) {
                val path = Path().apply { fillType = Path.FillType.EVEN_ODD }
                for (ring in polygon) {
                    var lon = center.lon
                    for ((index, point) in ring.withIndex()) {
                        lon += Math.IEEEremainder(point.lon - lon, 360.0)
                        val x = view.x(CarMercator.x(lon)).toFloat()
                        val y = view.y(CarMercator.y(point.lat)).toFloat()
                        if (index == 0) path.moveTo(x, y) else path.lineTo(x, y)
                    }
                    path.close()
                }
                paint.style = Paint.Style.FILL
                paint.color = color
                paint.alpha = 32
                canvas.drawPath(path, paint)
                paint.style = Paint.Style.STROKE
                paint.color = 0xcc122132.toInt()
                paint.strokeWidth = 5f * density
                canvas.drawPath(path, paint)
                paint.color = color
                paint.strokeWidth = 3f * density
                canvas.drawPath(path, paint)
            }
        }

        paint.style = Paint.Style.FILL
        canvas.save()
        canvas.translate(cx, cy)
        canvas.scale(density, density)
        paint.color = 0x440048ff
        canvas.drawCircle(0f, 0f, 21f, paint)
        paint.color = Color.WHITE
        canvas.drawCircle(0f, 0f, 13f, paint)
        paint.color = 0xff005bdf.toInt()
        canvas.drawCircle(0f, 0f, 10f, paint)
        if (heading != null) {
            canvas.rotate(heading.toFloat())
            paint.color = Color.WHITE
            canvas.drawPath(Path().apply {
                moveTo(0f, -7f); lineTo(6f, 6f); lineTo(0f, 3f); lineTo(-6f, 6f); close()
            }, paint)
        }
        canvas.restore()

        val attribution = "USGS The National Map · NOAA"
        paint.textSize = 12f * density
        paint.textSize *= min(1f, (area.width() - 16f * density).coerceAtLeast(1f) / paint.measureText(attribution))
        val left = area.right - paint.measureText(attribution) - 12f * density
        paint.color = 0xdd122132.toInt()
        canvas.drawRect(left, area.bottom - paint.textSize - 9f * density, area.right.toFloat(),
            area.bottom.toFloat(), paint)
        paint.color = Color.WHITE
        canvas.drawText(attribution, left + 6f * density, area.bottom - 5f * density, paint)
    }
}
