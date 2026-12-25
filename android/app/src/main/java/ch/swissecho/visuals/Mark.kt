package ch.swissecho.visuals

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.LinearGradient
import android.graphics.Paint
import android.graphics.Shader
import android.graphics.Typeface
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
import uniffi.swissecho.Station

private const val SIZE = 192
private val FILLER = setOf("radio", "fm", "the", "la", "le", "die", "der", "das", "swiss", "webradio", "music", "musique")

/** Kürzel für Sender ohne eigenes Logo: "Radio Bärner Schlagerwelt" wird "BS", "1000 Indie" wird "1000". */
fun initials(name: String): String {
    val all = name.split(Regex("[^\\p{L}\\p{M}\\p{N}]+")).filter { it.isNotEmpty() }
    val words = all.filter { it.lowercase() !in FILLER }.ifEmpty { all }
    val first = words.firstOrNull() ?: return "♪"
    if (first.any(Char::isDigit)) return first.take(4).uppercase()
    // Kurze Eigennamen in Grossbuchstaben ("KFM") sind selbst schon das Kürzel.
    if (first.length in 2..4 && first.all { it.isUpperCase() }) return first
    return words.take(2).joinToString("") { it.substring(0, it.offsetByCodePoints(0, 1)) }.uppercase()
}

/** Gestaltetes Icon in den festen Farben des Senders. */
fun mark(station: Station): Bitmap {
    val bitmap = Bitmap.createBitmap(SIZE, SIZE, Bitmap.Config.ARGB_8888)
    val canvas = Canvas(bitmap)
    val palette = paletteFor(station.id)
    val size = SIZE.toFloat()
    val paint = Paint(Paint.ANTI_ALIAS_FLAG)
    paint.shader = LinearGradient(
        0f, 0f, size, size,
        mix(palette.first, Color.Black, 0.25f).toArgb(), mix(palette.second, Color.Black, 0.6f).toArgb(), Shader.TileMode.CLAMP,
    )
    canvas.drawRect(0f, 0f, size, size, paint)
    paint.shader = null
    // Schallwellen aus der Ecke als wiederkehrendes Zeichen.
    paint.style = Paint.Style.STROKE
    paint.strokeWidth = size * 0.035f
    paint.color = Color.White.copy(alpha = 0.16f).toArgb()
    for (i in 1..4) canvas.drawCircle(size, size, size * 0.2f * i, paint)
    paint.style = Paint.Style.FILL
    paint.color = android.graphics.Color.WHITE
    paint.typeface = Typeface.create(Typeface.DEFAULT, Typeface.BOLD)
    paint.textAlign = Paint.Align.CENTER
    val text = initials(station.name)
    paint.textSize = size * 0.5f
    paint.textSize *= (size * 0.74f / paint.measureText(text)).coerceAtMost(1f)
    canvas.drawText(text, size / 2, size / 2 - (paint.ascent() + paint.descent()) / 2, paint)
    return bitmap
}
