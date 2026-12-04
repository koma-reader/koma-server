import dev.icerock.moko.resources.StringResource
import suwayomi.tachidesk.i18n.MR
import suwayomi.tachidesk.opds.util.OpdsDateUtil
import suwayomi.tachidesk.opds.util.OpdsStringUtil.encodeForOpdsURL
import suwayomi.tachidesk.opds.util.OpdsStringUtil.escapeXml
import suwayomi.tachidesk.opds.util.OpdsStringUtil.formatSourceName
import java.io.File
import java.util.Locale
import java.util.ResourceBundle

val out = File("rust/core/tests/fixtures/opds")
out.mkdirs()

fun hex(s: String): String = s.toByteArray(Charsets.UTF_8).joinToString("") { "%02x".format(it) }

fun write(name: String, lines: List<String>) {
    File(out, name).writeText(lines.joinToString("\n", postfix = "\n"), Charsets.UTF_8)
    println("wrote $name ${lines.size}")
}

val langs =
    Regex("\"([^\"]+)\"")
        .findAll(File("server/i18n/src/commonMain/moko-resources/files/languages.json").readText().substringAfter("[").substringBefore("]"))
        .map { it.groupValues[1] }
        .toList()
val supportedLocales = langs.map { Locale.forLanguageTag(it) }

val defaultLocale = Locale.forLanguageTag("en")

fun ctxToLocale(
    langParam: String?,
    acceptLanguage: String?,
): Any {
    langParam?.trim()?.takeIf { it.isNotBlank() }?.lowercase()?.let {
        val locale = Locale.forLanguageTag(it).takeIf { loc -> loc in supportedLocales }
        if (locale != null) {
            return locale
        }
    }
    val headerLang = acceptLanguage
    val result =
        if (headerLang == null || headerLang.isEmpty()) {
            defaultLocale
        } else {
            Locale.lookup(Locale.LanguageRange.parse(headerLang), supportedLocales) ?: defaultLocale
        }
    return result
}

val dateMillis = listOf(
    0L, 1L, 999L, 1000L, 1_000L, 1_000_000_000_000L,
    253_402_300_799_999L, 253_402_300_800_000L,
    -1L, -999L, -1000L, -86_400_000L, -2_208_988_800_000L,
    -62_135_596_800_000L, -62_135_596_800_001L, -62_167_219_200_000L, -62_167_219_200_001L,
    -100_000_000_000_000L, -621_672_192_000_000L,
    Long.MAX_VALUE, Long.MIN_VALUE, 4_102_444_800_000L, 1_234_567_890_123L,
)
write("dates.tsv", dateMillis.map { "$it\t${OpdsDateUtil.formatEpochMillisForOpds(it)}" })

val urlInputs = listOf(
    "",
    "a",
    "Action & Adventure",
    "a b",
    "a+b",
    "a/b?c=d&e",
    "~",
    "*",
    "-_.",
    "é",
    "你好",
    "😀",
    "a%20b",
    "\u0000",
    "\n",
    "\t",
    "A-Z_a-z.0-9*~!@#$%^&()",
    "ß",
    "İ",
    "ı",
    "Science Fiction (Sci-Fi)",
    "a\u00a0b",
    "1/2",
)
write("url-encode.tsv", urlInputs.map { "${hex(it)}\t${hex(it.encodeForOpdsURL())}" })

val xmlInputs = urlInputs + listOf("&", "<", ">", "\"", "'", "&&<<>>", "a>b", "line1\nline2", "\r\n")
write("escape-xml.tsv", xmlInputs.map { "${hex(it)}\t${hex(it.escapeXml())}" })

val sourceLangs = listOf(null, "", "   ", "all", "ALL", "All", "all ", "en", "EN", "eng", "ß", "ı", "ﬁ", "tr", "a\u00a0b", "\u2003", "\u001c", "zh-CN")
write(
    "source-name.tsv",
    sourceLangs.map { lang ->
        "${hex("Local source")}\t${lang?.let { hex(it) } ?: "-"}\t${hex(formatSourceName("Local source", lang))}"
    } +
        listOf(
            "${hex("")}\t${hex("de")}\t${hex(formatSourceName("", "de"))}",
            "${hex("名")}\t${hex("ja")}\t${hex(formatSourceName("名", "ja"))}",
        ),
)

fun formatSize(
    binary: Boolean,
    size: Long,
    locale: Locale,
): String =
    if (binary) {
        when {
            size >= 1_125_899_906_842_624 -> String.format(locale, "%.2f TiB", size / 1_125_899_906_842_624.0)
            size >= 1_073_741_824 -> String.format(locale, "%.2f GiB", size / 1_073_741_824.0)
            size >= 1_048_576 -> String.format(locale, "%.2f MiB", size / 1_048_576.0)
            size >= 1024 -> String.format(locale, "%.2f KiB", size / 1024.0)
            else -> "$size bytes"
        }
    } else {
        when {
            size >= 1_000_000_000_000 -> String.format(locale, "%.2f TB", size / 1_000_000_000_000.0)
            size >= 1_000_000_000 -> String.format(locale, "%.2f GB", size / 1_000_000_000.0)
            size >= 1_000_000 -> String.format(locale, "%.2f MB", size / 1_000_000.0)
            size >= 1_000 -> String.format(locale, "%.2f KB", size / 1_000.0)
            else -> "$size bytes"
        }
    }

val sizes = listOf(
    0L, 1L, 9L, 999L, 1000L, 1001L, 1023L, 1024L, 1025L, 1152L,
    1536L, 1_048_575L, 1_048_576L, 1_572_864L, 1_073_741_823L, 1_073_741_824L,
    1_610_612_736L, 1_099_511_627_776L, 1_125_899_906_842_623L, 1_125_899_906_842_624L,
    1_267_650_600_000_000L, 999_999_999_999L, 999_999_999_999_999L, 9_223_372_036_854_775_807L,
    -1L, -1024L, Long.MIN_VALUE, 1029L, 1029_120L, 1234L, 5678L, 12_345_678L,
)
write(
    "file-size.tsv",
    listOf("en", "de", "ar", "ja", "ru", "he", "zh-CN").flatMap { tag ->
        val locale = Locale.forLanguageTag(tag)
        listOf(true, false).flatMap { b -> sizes.map { s -> "$tag\t${if (b) 1 else 0}\t$s\t${hex(formatSize(b, s, locale))}" } }
    },
)

write(
    "decimal-separator.tsv",
    (langs + listOf("und", "nl", "sv", "fr-CA")).map { tag ->
        val symbols = java.text.DecimalFormatSymbols.getInstance(Locale.forLanguageTag(tag))
        "${hex(tag)}\t${hex(symbols.decimalSeparator.toString())}\t${hex(symbols.zeroDigit.toString())}"
    },
)

val tags = listOf(
    "", "en", "EN", "En", "de", "de-DE", "de-de", "de-DE-1996", "zh-CN", "zh-cn", "zh_CN",
    "iw", "he", "HE", "in", "ji", "ja", "ja-JP", "ar-EG", "sr-Latn-RS", "sr-latn-rs",
    "und", "x-private", "en-US-u-ca-buddhist", "en-u-ca-buddhist", "zh-Hans-CN", "zh-Hant-TW",
    "en;q=0.5", "*", "  ", "0", "-", "en-", "-en", "abcd-efgh", "toolonglanguage", "en-1234",
    "no-bok", "bu", "BU", "en-BU", "qtp", "i-klingon", "en-x", "en-a-bbb",
)
write(
    "language-tag.tsv",
    tags.filterNot { it.contains("-u-") || it.startsWith("x-") }.map { tag ->
        val l = Locale.forLanguageTag(tag)
        "${hex(tag)}\t${hex(l.toLanguageTag())}\t${hex(l.language)}\t${hex(l.script)}\t${hex(l.country)}\t${hex(l.variant)}"
    },
)

write(
    "language-tag-ext.tsv",
    tags.filter { it.contains("-u-") || it.startsWith("x-") }.map { tag ->
        val l = Locale.forLanguageTag(tag)
        "${hex(tag)}\t${hex(l.language)}\t${hex(l.script)}\t${hex(l.country)}\t${hex(l.variant)}\t${hex(l.toLanguageTag())}"
    },
)

fun describe(result: Any): String =
    when (result) {
        is Locale -> "OK:${result.toLanguageTag()}"
        else -> "OK:$result"
    }

val contextCases = listOf(
    null to null,
    null to "",
    "" to null,
    "   " to null,
    "\u00a0" to null,
    "en" to null,
    "EN" to null,
    " en " to null,
    "de" to null,
    "de-DE" to null,
    "zh-CN" to null,
    "zh-cn" to null,
    "zh_CN" to null,
    "iw" to null,
    "he" to null,
    "ja-JP" to null,
    "xx" to null,
    "*" to null,
    "en;q=0.5" to null,
    "sr-Latn" to null,
    "en-US-u-ca-buddhist" to null,
    null to "de",
    null to "DE",
    null to "fr,de;q=0.8",
    null to "fr;q=0.5,de;q=0.9",
    null to "de;q=0.1,fr;q=0.9",
    null to "*",
    null to "en-US,en;q=0.9",
    null to "xx",
    null to "de-DE",
    null to "zh-CN",
    null to "zh-TW",
    null to "zh",
    null to "he",
    null to "iw",
    null to "ja,pl;q=0.5",
    null to "de;q=0",
    null to "en;q=0.000",
    null to "garbage",
    null to ";;",
    null to "en,",
    null to ",",
    null to "en;q=2",
    null to "de-",
    null to "*;q=0.1",
    null to "en-US-x-private",
    null to "en;q=abc",
    null to "en;q=1.5",
    null to " en ",
    "" to "de",
    "  " to "de",
    "xx" to "de",
    "en" to "de",
    "de" to "fr",
    null to "aao",
    null to "ar-aao",
    null to "aeb",
    null to "ajp",
    null to "cdo",
    null to "cmn",
    null to "en-gb-oed",
    null to "en-BU",
    null to "he,iw;q=0.5",
    null to "iw,he;q=0.5",
    null to "de;q=0,en;q=0.5",
    null to "DE;q=0.0,FR;q=0.5",
    "ja" to "de",
    "en-u-ca-buddhist" to null,
    "en-u-ca-buddhist" to "de",
)

fun undefinedCase(): String? = null

write(
    "resolve.tsv",
    contextCases.map { (lang, header) ->
        val result =
            try {
                describe(ctxToLocale(lang, header))
            } catch (e: Throwable) {
                "ERR:${e::class.java.name}:${e.message}"
            }
        "${lang?.let { hex(it) } ?: "-"}\t${header?.let { hex(it) } ?: "-"}\t${hex(result)}"
    },
)

val headerCases = listOf(
    "", "en", "DE", "fr,de;q=0.8", "fr;q=0.5,de;q=0.9", "de;q=0.1,fr;q=0.9", "*",
    "en-US,en;q=0.9", "xx", "de-DE", "zh-CN", "zh-TW", "zh", "he", "iw", "ja,pl;q=0.5",
    "de;q=0", "garbage", ";;", "en,", ",", "en;q=2", "de-", "*;q=0.1", "en;q=abc",
    "en;q=1.5", " en ", "zh-Hans", "zh-Hant", "pt-BR", "en-US-x-private", "*;q=0.5,de;q=0.9",
    "aao", "ar-aao", "aeb", "ajp", "cdo", "cmn", "en-gb-oed", "en-BU", "he,iw;q=0.5", "iw,he;q=0.5",
    "de;q=0,en;q=0.5", "DE;q=0.0,FR;q=0.5", "accept-language: fr,de;q=0.8", "accept-language:de",
)
write(
    "ranges.tsv",
    headerCases.map { header ->
        val parsed =
            try {
                Locale.LanguageRange.parse(header).joinToString("|") { "${it.range}:${it.weight}" }
            } catch (e: Throwable) {
                "ERR:${e::class.java.name}:${e.message}"
            }
        val looked =
            try {
                Locale.lookup(Locale.LanguageRange.parse(header), supportedLocales)?.toLanguageTag() ?: "NULL"
            } catch (e: Throwable) {
                "ERR:${e::class.java.name}:${e.message}"
            }
        "${hex(header)}\t${hex(parsed)}\t${hex(looked)}"
    },
)

val control = ResourceBundle.Control.getNoFallbackControl(ResourceBundle.Control.FORMAT_DEFAULT)
val loader = MR::class.java.classLoader

fun bundle(locale: Locale): ResourceBundle = ResourceBundle.getBundle("localization/suwayomitachideski18n_mokoBundle", locale, loader, control)

val base = bundle(Locale.ROOT)
val keys = base.keySet().sorted()

write(
    "strings.tsv",
    supportedLocales.flatMap { locale ->
        val b = bundle(locale)
        keys.map { key -> "${locale.toLanguageTag()}\t$key\t${hex(b.getString(key))}" }
    },
)

val formattedKeys = keys.filter { base.getString(it).contains("%") }

fun argsFor(
    template: String,
    tricky: Boolean,
): List<Any> {
    val conv = Regex("%(\\d+)\\$([sd])").findAll(template).associate { it.groupValues[1].toInt() to it.groupValues[2] }.toSortedMap()
    val max = conv.keys.maxOrNull() ?: 0
    return (1..max).map { i ->
        when (conv[i]) {
            "d" -> if (tricky) listOf(Int.MIN_VALUE, 0, 3)[i - 1] else 1234567 - i
            else ->
                if (tricky) {
                    listOf("Fixture A & <B> é 你好 😀", "Chapter 1 \"quoted\" 'single'", "第三 \"章\"").getOrElse(i - 1) { "x" }
                } else {
                    listOf("Fixture A", "Chapter 1").getOrElse(i - 1) { "x" }
                }
        }
    }
}

write(
    "format.tsv",
    supportedLocales.flatMap { locale ->
        formattedKeys.flatMap { key ->
            val template = bundle(locale).getString(key)
            listOf(false, true).map { tricky ->
                val args = argsFor(template, tricky)
                val result =
                    try {
                        String.format(locale, template, *args.toTypedArray())
                    } catch (e: Throwable) {
                        "ERR:${e::class.java.name}:${e.message}"
                    }
                val spec = args.joinToString("|") { if (it is Int) "i:$it" else "s:${hex(it as String)}" }
                "${locale.toLanguageTag()}\t$key\t$spec\t${hex(result)}"
            }
        }
    },
)

val res: StringResource = MR.strings.opds_feeds_root
write(
    "resource-direct.tsv",
    langs.map { tag ->
        val locale = Locale.forLanguageTag(tag)
        "${hex(tag)}\t${hex(res.localized(locale))}\t${hex(MR.strings.opds_error_manga_not_found.localized(locale, 7))}"
    },
)