import java.io.File

fun rustStr(s: String): String {
    val sb = StringBuilder("\"")
    var i = 0
    while (i < s.length) {
        val cp = s.codePointAt(i)
        when {
            cp == 0x5c -> sb.append("\\\\")
            cp == 0x22 -> sb.append("\\\"")
            cp in 32..126 -> sb.append(cp.toChar())
            else -> sb.append("\\u{").append(cp.toString(16)).append("}")
        }
        i += Character.charCount(cp)
    }
    return sb.append('"').toString()
}

val cls = Class.forName("org.jsoup.nodes.EntitiesData")
fun points(name: String): String {
    val f = cls.getDeclaredField(name)
    f.isAccessible = true
    return f.get(null) as String
}

fun namesOf(data: String): List<String> =
    data.split("&").filter { it.isNotEmpty() }.map { it.substringBefore('=') }

fun emit(data: String, rustName: String, sb: StringBuilder) {
    val names = namesOf(data).distinct().sorted()
    sb.append("pub const ").append(rustName).append(": &[(&str, &str)] = &[\n")
    for (n in names) {
        val v = org.jsoup.nodes.Entities.getByName(n) ?: error("missing $n")
        sb.append("    (").append(rustStr(n)).append(", ").append(rustStr(v)).append("),\n")
    }
    sb.append("];\n")
}

val sb = StringBuilder()
emit(points("fullPoints"), "HTML_ENTITIES", sb)
sb.append("\n")
emit(points("basePoints"), "HTML_BASE_ENTITIES", sb)
File("rust/core/src/track/html_entities.rs").writeText(sb.toString(), Charsets.UTF_8)
println("entries: " + namesOf(points("fullPoints")).distinct().size + " base: " + namesOf(points("basePoints")).distinct().size)