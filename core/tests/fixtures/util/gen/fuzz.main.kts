import eu.kanade.tachiyomi.util.chapter.ChapterRecognition
import eu.kanade.tachiyomi.util.chapter.ChapterSanitizer
import eu.kanade.tachiyomi.util.lang.compareToCaseInsensitiveNaturalOrder
import java.util.Random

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

fun rustNum(d: Double): String = when {
    d.isNaN() -> "f64::NAN"
    d == Double.POSITIVE_INFINITY -> "f64::INFINITY"
    d == Double.NEGATIVE_INFINITY -> "f64::NEG_INFINITY"
    d == 0.0 && 1.0 / d < 0 -> "-0.0"
    else -> {
        val t = d.toString()
        if (!t.contains('.') && !t.contains('E')) return "$t.0"
        val (mantissa, exponent) = if (t.contains('E')) t.split("E") else listOf(t, "")
        val (integer, fraction) = if (mantissa.contains('.')) mantissa.split(".") else listOf(mantissa, "0")
        fun groupRight(s: String): String =
            s.reversed().chunked(3).joinToString("_").reversed()
        fun groupLeft(s: String): String = s.chunked(3).joinToString("_")
        val grouped = groupRight(integer) + "." + groupLeft(fraction)
        if (exponent.isEmpty()) grouped else grouped + "E" + exponent
    }
}

fun main() {
    val tokens = listOf(
        "Manga", "manga", "MANGA", "Bleach", "Chapter", "chapter", "Ch.", "ch.", "CH.",
        "vol", "Vol", "VOL.", "version", "Version", "volume", "season", "Season", "s", "v", "ver",
        "extra", "special", "omake", "Extra", "No.", "no.", "#", "(", ")", "[", "]", ":", ";",
        "0", "1", "2", "9", "10", "007", "12", "34", "567", "0.5", ".5", "1.25", "1.234567890123456789",
        "999999999999999999999999", "-", ",", ".", "..", " ", "  ", "\t", "\u00a0", "\u2003",
        "a", "b", "z", "Z", "é", "É", "ß", "İ", "日", "語", "①", "😀", "💩", "_", "+", "e", "E",
        "Σ", "ς", "Α", "ǅ", "\u0301", "'",
    )
    val titles = listOf("Manga", "", "Bleach", "日本語", "Manga!", "Man ga", "😀 Manga")
    val random = Random(20261204)
    val cases = mutableListOf<Triple<String, String, Double>>()
    repeat(400) {
        val title = titles[random.nextInt(titles.size)]
        val length = 1 + random.nextInt(8)
        val name = buildString {
            repeat(length) {
                append(tokens[random.nextInt(tokens.size)])
                if (random.nextBoolean()) append(" ")
            }
        }
        cases.add(Triple(title, name, ChapterRecognition.parseChapterNumber(title, name, null)))
    }
    for (name in listOf("1", "a1", "0", "999999999999999999999999999999999999999", "1.5a", "1.a", "ch. 5", "vol1", "s1 x2 3", ".5", "-1", "1,5")) {
        cases.add(Triple("Manga", name, ChapterRecognition.parseChapterNumber("Manga", name, null)))
    }
    println("pub const CHAPTER_CASES: &[(&str, &str, f64)] = &[")
    for ((title, name, value) in cases) {
        println("    (" + rustStr(title) + ", " + rustStr(name) + ", " + rustNum(value) + "),")
    }
    println("];")

    val sanCases = mutableListOf<Triple<String, String, String>>()
    repeat(150) {
        val title = titles[random.nextInt(titles.size)]
        val length = 1 + random.nextInt(8)
        val text = buildString {
            repeat(length) {
                append(tokens[random.nextInt(tokens.size)])
                if (random.nextBoolean()) append(" ")
            }
        }
        sanCases.add(Triple(text, title, with(ChapterSanitizer) { text.sanitize(title) }))
    }
    println("pub const SANITIZE_CASES: &[(&str, &str, &str)] = &[")
    for ((text, title, value) in sanCases) {
        println("    (" + rustStr(text) + ", " + rustStr(title) + ", " + rustStr(value) + "),")
    }
    println("];")

    val compareTokens = listOf("a", "A", "b", "Z", "z", "0", "1", "01", "10", "é", "É", "日", "😀", "İ", "ß", "ẞ", "-", ".", " ", "_", "9999999999999999999999", "Σ", "ς", "ǅ")
    println("pub const COMPARE_CASES: &[(&str, &str, i32)] = &[")
    repeat(200) {
        fun word(): String = (1 + random.nextInt(5)).let { n ->
            (0 until n).joinToString("") { compareTokens[random.nextInt(compareTokens.size)] }
        }
        val left = word()
        val right = word()
        val result = left.compareToCaseInsensitiveNaturalOrder(right).coerceIn(-1, 1)
        println("    (" + rustStr(left) + ", " + rustStr(right) + ", " + result + "),")
    }
    println("];")
}
main()