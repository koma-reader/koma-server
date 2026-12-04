import suwayomi.tachidesk.opds.dto.OpdsMangaFilter
import suwayomi.tachidesk.opds.dto.PrimaryFilterType
import java.io.File

val out = File("rust/core/tests/fixtures/opds")
out.mkdirs()

fun hex(s: String): String = s.toByteArray(Charsets.UTF_8).joinToString("") { "%02x".format(it) }

fun field(value: Any?): String =
    when (value) {
        null -> "-"
        is String -> hex(value)
        is Int -> value.toString()
        is Long -> value.toString()
        is Boolean -> value.toString()
        else -> error("unsupported $value")
    }

fun fmt(f: OpdsMangaFilter): String =
    listOf(
        f.sourceId?.toString() ?: "-",
        f.categoryId?.toString() ?: "-",
        f.statusId?.toString() ?: "-",
        f.langCode?.let(::hex) ?: "-",
        f.genre?.let(::hex) ?: "-",
        f.sort?.let(::hex) ?: "-",
        f.filter?.let(::hex) ?: "-",
        f.primaryFilter.name,
        hex(f.toCrossFilterQueryParameters()),
    ).joinToString("\t")

val bases = listOf(
    "empty" to OpdsMangaFilter(),
    "full" to OpdsMangaFilter(
        sourceId = 1L,
        categoryId = 2,
        statusId = 3,
        langCode = "en us",
        genre = "Sci & Fi",
        sort = "alpha_asc",
        filter = "unread",
        primaryFilter = PrimaryFilterType.SOURCE,
    ),
    "negative" to OpdsMangaFilter(
        sourceId = -1L,
        categoryId = Int.MIN_VALUE,
        statusId = Int.MAX_VALUE,
        langCode = "é 你好 😀",
        genre = "",
        primaryFilter = PrimaryFilterType.LANGUAGE,
    ),
)

val keys = listOf("source_id", "category_id", "status_id", "lang_code", "genre", "sort", "filter", "other", "")
val values = listOf("42", "-7", "999999999999999999999", "", "0", "+5", "5 ", " sci fi & more ", "zh-CN", "\u00a0")

val rows = mutableListOf<String>()
for ((name, base) in bases) {
    rows.add(listOf(name, "identity", fmt(base), fmt(base)).joinToString("\t"))
    for (key in keys) {
        rows.add(listOf(name, "without:${hex(key)}", fmt(base), fmt(base.without(key))).joinToString("\t"))
        for (value in values) {
            rows.add(listOf(name, "with:${hex(key)}:${hex(value)}", fmt(base), fmt(base.with(key, value))).joinToString("\t"))
        }
    }
}

File(out, "filter.tsv").writeText(rows.joinToString("\n", postfix = "\n"), Charsets.UTF_8)
println("wrote filter.tsv ${rows.size}")