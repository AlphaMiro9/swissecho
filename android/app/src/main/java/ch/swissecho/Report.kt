package ch.swissecho

import java.net.URLEncoder

/** Unsere Seite für Code, Neuigkeiten und Meldungen. */
const val GITHUB = "https://github.com/AlphaMiro9/swissecho"

/** Neuste Version zum Ansehen und Holen. */
const val RELEASES = "$GITHUB/releases/latest"

/** Vorausgefüllte Meldung auf GitHub; abgeschickt wird sie erst dort. Der Text hat das Format von curation.toml. */
fun reportLink(id: String, name: String, url: String): String {
    fun quoted(s: String) = s.replace("\\", "\\\\").replace("\"", "\\\"")
    fun encoded(s: String) = URLEncoder.encode(s, "UTF-8")
    val body = "```toml\n[[add]]\nid = \"${quoted(id)}\"\nname = \"${quoted(name)}\"\nurl = \"${quoted(url)}\"\n```\n"
    return "$GITHUB/issues/new?title=${encoded("Fehlender Sender: $name")}&body=${encoded(body)}"
}

/** Was als Stream-Adresse eingetippt wurde, mit ergänztem «https://»; leer, wenn es keine Adresse ist. */
fun streamAddress(text: String): String {
    val address = text.trim()
    val full = if ("://" in address) address else "https://$address"
    val host = full.substringAfter("://").substringBefore('/').substringBefore(':')
    val web = full.startsWith("https://") || full.startsWith("http://")
    return if (web && '.' in host.trim('.') && full.none(Char::isWhitespace)) full else ""
}
