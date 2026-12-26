package ch.swissecho.ui

import android.text.format.DateUtils
import android.widget.Toast
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.fromHtml
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.dp
import ch.swissecho.R

private val TAG = Regex("</?[a-zA-Z][^<>]*>")
private val HIDDEN = Regex("<(script|style)\\b", RegexOption.IGNORE_CASE)
private val ADDRESS = Regex("https?://[^\\s<>\"]+[^\\s<>\".,;:!?)]")

/** Entfernt Skripte und Stile samt Inhalt. Ein einzelner Ausdruck dafür brauchte bei bösartigem Text quadratisch lange. */
private fun visible(raw: String): String {
    val out = StringBuilder()
    val open = mutableSetOf<String>()
    var from = 0
    while (true) {
        val start = HIDDEN.find(raw, from) ?: break
        val name = start.groupValues[1].lowercase()
        val end = if (name in open) -1 else raw.indexOf("</$name>", start.range.last, ignoreCase = true)
        if (end < 0) {
            // Hier endet keines mehr; weitere desselben Namens gar nicht erst suchen.
            open += name
            out.append(raw, from, start.range.last + 1)
            from = start.range.last + 1
        } else {
            out.append(raw, from, start.range.first)
            from = end + name.length + 3
        }
    }
    return out.append(raw, from, raw.length).toString()
}

/** Shownotes kommen als HTML oder als reiner Text; danach ist beides HTML mit antippbaren Adressen. */
internal fun notesHtml(raw: String): String {
    fun linked(text: String) = ADDRESS.replace(text) { "<a href=\"${it.value}\">${it.value}</a>" }
    if (!TAG.containsMatchIn(raw)) {
        val safe = raw.trim().replace(Regex("&(?!#?\\w+;)"), "&amp;").replace("<", "&lt;")
        return linked(safe).replace("\r\n", "\n").replace("\n", "<br>")
    }
    val clean = visible(raw).replace(Regex("(?i)<img\\b[^<>]*>"), "")
    // Viele schreiben Adressen auch in HTML nur als Text hin; bestehende Links bleiben, wie sie sind.
    val out = StringBuilder()
    var inside = false
    var from = 0
    for (tag in TAG.findAll(clean)) {
        val text = clean.substring(from, tag.range.first)
        out.append(if (inside) text else linked(text)).append(tag.value)
        if (tag.value.startsWith("<a ", true)) inside = true
        if (tag.value.equals("</a>", true)) inside = false
        from = tag.range.last + 1
    }
    return out.append(linked(clean.substring(from))).toString()
}

/** Die ersten Worte der Shownotes in einer Zeile. */
@Composable
fun rememberPreview(notes: String): String =
    remember(notes) { AnnotatedString.fromHtml(notesHtml(notes.take(600))).text.replace(Regex("\\s+"), " ").trim() }

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun NotesSheet(title: String, time: Long, notes: String, close: () -> Unit) {
    val colors = MaterialTheme.colorScheme
    val context = LocalContext.current
    val browser = LocalUriHandler.current
    val text = remember(notes, colors.primary) {
        AnnotatedString.fromHtml(
            notesHtml(notes), TextLinkStyles(SpanStyle(color = colors.primary, textDecoration = TextDecoration.Underline)),
        ) { link ->
            // Der Text stammt vom Podcast: nur gewöhnliche Adressen öffnen, nichts, was andere Apps steuert.
            val url = (link as? LinkAnnotation.Url)?.url.orEmpty()
            if (listOf("https://", "http://", "mailto:").any { url.startsWith(it, true) }) {
                runCatching { browser.openUri(url) }.onFailure { Toast.makeText(context, R.string.load_failed, Toast.LENGTH_SHORT).show() }
            }
        }
    }
    ModalBottomSheet(onDismissRequest = close) {
        Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).navigationBarsPadding().padding(start = 24.dp, end = 24.dp, bottom = 24.dp)) {
            if (time > 0) {
                Text(
                    DateUtils.formatDateTime(context, time, DateUtils.FORMAT_SHOW_DATE or DateUtils.FORMAT_SHOW_YEAR),
                    color = colors.onSurfaceVariant, style = MaterialTheme.typography.labelLarge,
                )
            }
            Text(title, Modifier.padding(top = 2.dp, bottom = 14.dp).semantics { heading() }, style = MaterialTheme.typography.titleLarge)
            SelectionContainer { Text(text, color = colors.onSurface, style = MaterialTheme.typography.bodyLarge) }
        }
    }
}
