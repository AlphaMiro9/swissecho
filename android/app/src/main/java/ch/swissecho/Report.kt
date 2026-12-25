package ch.swissecho

import java.net.URLEncoder

private const val ISSUES = "https://github.com/AlphaMiro9/swissecho/issues/new"

/** Vorausgefüllte Meldung auf GitHub; abgeschickt wird sie erst dort. Der Text hat das Format von curation.toml. */
fun reportLink(id: String, name: String, url: String): String {
    fun quoted(s: String) = s.replace("\\", "\\\\").replace("\"", "\\\"")
    fun encoded(s: String) = URLEncoder.encode(s, "UTF-8")
    val body = "```toml\n[[add]]\nid = \"${quoted(id)}\"\nname = \"${quoted(name)}\"\nurl = \"${quoted(url)}\"\n```\n"
    return "$ISSUES?title=${encoded("Fehlender Sender: $name")}&body=${encoded(body)}"
}
