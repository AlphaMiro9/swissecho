package ch.swissecho

import org.json.JSONArray
import org.json.JSONObject

/** Eine Gruppe von Favoriten in selbst gewählter Reihenfolge. Die erste hat keinen Namen. */
data class Group(val name: String, val ids: List<String>)

/** Zeile der Bearbeitungsliste: eine Überschrift oder ein Sender. */
sealed interface Line {
    data class Header(val name: String) : Line
    data class Item(val id: String) : Line
}

/** Jeder Sender steht nur einmal, jeder Gruppenname auch, und die erste Gruppe ist die ohne Namen. */
fun tidy(groups: List<Group>): List<Group> {
    val seen = mutableSetOf<String>()
    val merged = linkedMapOf("" to mutableListOf<String>())
    for (g in groups) merged.getOrPut(g.name.trim()) { mutableListOf() } += g.ids.filter(seen::add)
    return merged.map { Group(it.key, it.value) }
}

fun rows(groups: List<Group>): List<Line> =
    groups.flatMap { g -> (if (g.name.isEmpty()) emptyList() else listOf(Line.Header(g.name))) + g.ids.map(Line::Item) }

fun groups(rows: List<Line>): List<Group> {
    val out = mutableListOf(Group("", emptyList()))
    for (row in rows) {
        when (row) {
            is Line.Header -> out += Group(row.name, emptyList())
            is Line.Item -> out[out.lastIndex] = out.last().let { it.copy(ids = it.ids + row.id) }
        }
    }
    return tidy(out)
}

/**
 * Legt [item] beim Ziehen auf [target] ab. Eine Überschrift heisst immer "in diese Gruppe": Würde man mit ihr
 * die Plätze tauschen, spränge der Sender bei jedem Zittern des Fingers hinein und wieder hinaus.
 */
fun dropped(rows: List<Line>, item: Line, target: Line): List<Line> {
    val start = rows.indexOf(item)
    val end = rows.indexOf(target)
    if (start < 0 || end < 0 || start == end) return rows
    if (target is Line.Header) return rows.toMutableList().apply { removeAt(start); add(indexOf(target) + 1, item) }
    return rows.toMutableList().apply { add(end, removeAt(start)) }
}

/** Hängt [id] an die Gruppe [name] an; gibt es sie noch nicht, entsteht sie. */
fun moveTo(groups: List<Group>, id: String, name: String): List<Group> {
    val rest = groups.map { it.copy(ids = it.ids - id) }
    return tidy(rest + Group(name, listOf(id)))
}

fun toJson(groups: List<Group>): JSONArray =
    JSONArray(groups.map { JSONObject().put("name", it.name).put("ids", JSONArray(it.ids)) })

fun groupsFrom(json: JSONArray): List<Group> = tidy(
    List(json.length()) { i ->
        val g = json.getJSONObject(i)
        val ids = g.getJSONArray("ids")
        Group(g.getString("name").take(40), List(ids.length()) { ids.getString(it) })
    },
)
