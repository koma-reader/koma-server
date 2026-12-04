import eu.kanade.tachiyomi.util.chapter.ChapterRecognition
import eu.kanade.tachiyomi.util.chapter.ChapterSanitizer
import eu.kanade.tachiyomi.util.lang.Hash
import eu.kanade.tachiyomi.util.lang.chop
import eu.kanade.tachiyomi.util.lang.truncateCenter
import eu.kanade.tachiyomi.util.lang.byteSize
import eu.kanade.tachiyomi.util.lang.takeBytes
import eu.kanade.tachiyomi.util.lang.compareToCaseInsensitiveNaturalOrder
import suwayomi.tachidesk.manga.impl.util.storage.ImageUtil
import java.io.File
import java.net.URLConnection

fun esc(s: String): String {
    val sb = StringBuilder()
    for (c in s) {
        if (c.code in 32..126) sb.append(c) else sb.append("\\u%04x".format(c.code))
    }
    return sb.toString()
}

fun show(f: () -> Any?): String = try { f()?.let { if (it is String) esc(it) else it.toString() } ?: "null" } catch (e: Throwable) { "THROW " + e.javaClass.simpleName }

fun parse(manga: String, name: String, number: Double?): String = show { ChapterRecognition.parseChapterNumber(manga, name, number) }

fun main() {
    println("PARSE")
    val parses = listOf(
        Triple("Bleach", "Bleach 567: Down With Snowwhite", null),
        Triple("Bleach", "Bleach 567a", null),
        Triple("Bleach", "Bleach 567.5", null),
        Triple("Manga", "Manga Vol.1 Ch. 4: Misrepresentation", null),
        Triple("Manga", "Manga 12 extra", null),
        Triple("Manga", "Manga 12 special", null),
        Triple("Manga", "Manga 12 omake", null),
        Triple("Manga", "Manga 12 v.1 vol004 version1243 volume64", null),
        Triple("Manga", "no number here", null),
        Triple("Manga", "Manga 0", null),
        Triple("Manga", "Manga -1", null),
        Triple("Manga", "Manga 1.234567890123456789", null),
        Triple("Manga", "Manga 999999999999999999999999999999999999", null),
        Triple("Manga", "Mângá ①② 5", null),
        Triple("Manga", "MANGA 7.5a", null),
        Triple("Manga", "Ch. 12", null),
        Triple("Manga", "ch.12", null),
        Triple("Manga", "ch. 12", null),
        Triple("Manga", "ch.  12a.5", null),
        Triple("Manga", "Chapter 12", null),
        Triple("Manga", "Manga v2 12", null),
        Triple("Manga", "Manga 12 v2", null),
        Triple("Manga", "Manga 12 v2 34", null),
        Triple("Manga", "Manga season 2 12", null),
        Triple("Manga", "Manga s2 12", null),
        Triple("Manga", "Manga 12.5.6", null),
        Triple("Manga", "Manga 12a5", null),
        Triple("Manga", "Manga 12  extra", null),
        Triple("Manga", "Manga 12 SPECIAL", null),
        Triple("Manga", "Manga 12.extra", null),
        Triple("Manga", "Manga 12a extra", null),
        Triple("Manga", "Manga .5", null),
        Triple("Manga", "Manga 0.0", null),
        Triple("Manga", "Manga 007", null),
        Triple("Manga", "Manga 1,5", null),
        Triple("Manga", "Manga 1-5", null),
        Triple("Manga", "Manga 1 - 5", null),
        Triple("Manga", "Manga 1.5a", null),
        Triple("Manga", "Manga 1.a", null),
        Triple("Manga", "Manga 1.z", null),
        Triple("Manga", "Manga 1.zz", null),
        Triple("Manga", "Manga 1.\u0430", null),
        Triple("Manga", "manga 3", null),
        Triple("Manga!", "Manga! 3", null),
        Triple("", "", null),
        Triple("", "12", null),
        Triple("Manga", "", null),
        Triple("Manga", "Manga 9", 8.0),
        Triple("Manga", "Manga 9", -2.0),
        Triple("Manga", "Manga 9", -1.0),
        Triple("Manga", "Manga 9", -1.5),
        Triple("Manga", "Manga 9", 0.0),
        Triple("Manga", "Manga 9", 100.0),
        Triple("Manga", "Manga 9", Double.NaN),
        Triple("Manga", "Manga 9", Double.POSITIVE_INFINITY),
        Triple("Manga", "Manga 9", Double.NEGATIVE_INFINITY),
        Triple("Manga", "Manga 12 vol. 5", null),
        Triple("Manga", "Manga 12 Volume5", null),
        Triple("Manga", "Manga 12 v_5", null),
        Triple("Manga", "Manga 12 v😀5", null),
        Triple("Manga", "Manga 12 vol12 3", null),
        Triple("Manga", "Manga 12 season2", null),
        Triple("Manga", "Manga s12", null),
        Triple("Manga", "Manga 12 s12", null),
        Triple("Manga", "Manga 12 s_12", null),
        Triple("Manga", "Manga 12\u00a0extra", null),
        Triple("Manga", "Manga 12\u2003special", null),
        Triple("Manga", "Manga 12\u000bextra", null),
        Triple("Manga", "Manga 12\u001cextra", null),
        Triple("Manga", "Manga \u001c12\u001d", null),
        Triple("Manga", "\u00a0Manga 12\u2007", null),
        Triple("Manga", "Manga 12 а", null),
        Triple("Manga", "Manga 12a.5", null),
        Triple("Manga", "Manga 12.a.5", null),
        Triple("Manga", "Manga 12..a", null),
        Triple("Manga", "Manga 12...", null),
        Triple("Manga", "Manga 00012", null),
        Triple("Manga", "Manga 4294967296", null),
        Triple("Manga", "Manga 1e5", null),
        Triple("Manga", "Manga Infinity", null),
        Triple("Manga", "Manga 9007199254740993", null),
        Triple("Manga", "Manga 1.7976931348623157E308", null),
        Triple("Manga", "Manga 4.9E-324", null),
        Triple("Manga", "Manga évol1 2", null),
        Triple("Manga", "Manga " + "9".repeat(400), null),
        Triple("Manga", "Manga xvol1 2", null),
        Triple("Manga", "Manga _vol1 2", null),
        Triple("Manga", "Manga 日vol1 2", null),
        Triple("Manga", "Manga 😀vol1 2", null),
        Triple("Σ2", "aΣ2 5", null),
        Triple("Σ", "Σ 5", null),
        Triple("ΑΣ", "ΑΣ 5", null),
        Triple("Σ", "aΣ 5", null),
        Triple("ΑΣ2", "xΑΣ2 5", null),
        Triple("ǅ2", "aǅ2 5", null),
        Triple("İ2", "aİ2 5", null),
        Triple("Σ", "a\u0301Σ 5", null),
        Triple("Α'Σ2", "xΑ'Σ2 5", null),
    )
    for ((m, n, num) in parses) println(esc(m) + "|" + esc(n) + "|" + num + " -> " + parse(m, n, num))

    println("SAN")
    val sans = listOf(
        "  Chapter 5 - Title  " to "Chapter",
        "Chapter 5 - Title" to "Chapter",
        "---___5 :" to "",
        "\u00a0\u2007\u202f Title \u3000" to "",
        "Émoji 😀 Title" to "",
        "ChapterTitle" to "Chapter",
        "  Chapter  5  " to "  ",
        "-_- ,:5: , -_-" to "",
        "\u001c5\u001f" to "",
        "\u00855\u0085" to "",
        "\u180e5\u180e" to "",
        "😀5😀" to "",
        "" to "",
        "Title" to "TitleLonger",
        "Title" to "Title",
        "TitleTitle" to "Title",
        "\t\n\u000b\u000c\r 5" to "",
        "5-" to "-",
    )
    for ((s, t) in sans) println(esc(s) + "|" + esc(t) + " -> " + show { with(ChapterSanitizer) { s.sanitize(t) } })

    println("HASH")
    for (s in listOf("hello", "", "日本語😀", "a", "\u0000", "The quick brown fox")) {
        println(esc(s) + " -> " + Hash.sha256(s) + " " + Hash.md5(s))
    }
    println("BYTES -> " + Hash.sha256(byteArrayOf(0, -1, 127, -128)) + " " + Hash.md5(byteArrayOf(0, -1, 127, -128)))
    println("EMPTYB -> " + Hash.sha256(byteArrayOf()) + " " + Hash.md5(byteArrayOf()))

    println("STR")
    println("chop|hello world|5| -> " + show { "hello world".chop(5) })
    println("chop|hello|5| -> " + show { "hello".chop(5) })
    println("chop|hello world|8|.. -> " + show { "hello world".chop(8, "..") })
    println("chop|日本語テキスト|3| -> " + show { "日本語テキスト".chop(3) })
    println("chop|😀😀😀|2| -> " + show { "😀😀😀".chop(2) })
    println("chop|😀😀😀|3| -> " + show { "😀😀😀".chop(3) })
    println("chop|😀😀😀|4| -> " + show { "😀😀😀".chop(4) })
    println("chop|a😀b|2| -> " + show { "a😀b".chop(2) })
    println("chop|hello|-1| -> " + show { "hello".chop(-1) })
    println("chop|hello|0| -> " + show { "hello".chop(0) })
    println("chop|hello|1|.. -> " + show { "hello".chop(1, "..") })
    println("chop|hello|2|... -> " + show { "hello".chop(2, "...") })
    println("trunc|hello world|7| -> " + show { "hello world".truncateCenter(7) })
    println("trunc|hello|5| -> " + show { "hello".truncateCenter(5) })
    println("trunc|日本語テキスト|4| -> " + show { "日本語テキスト".truncateCenter(4) })
    println("trunc|😀😀😀😀|4| -> " + show { "😀😀😀😀".truncateCenter(4) })
    println("trunc|hello|-1| -> " + show { "hello".truncateCenter(-1) })
    println("trunc|hello|2| -> " + show { "hello".truncateCenter(2) })
    println("trunc|hello|3| -> " + show { "hello".truncateCenter(3) })
    println("trunc|hello|4| -> " + show { "hello".truncateCenter(4) })
    println("trunc|hello|6| -> " + show { "hello".truncateCenter(6) })
    println("trunc|😀😀😀😀|6| -> " + show { "😀😀😀😀".truncateCenter(6) })
    println("trunc|abcdef|6|.. -> " + show { "abcdef".truncateCenter(6, "..") })
    println("trunc|abcdef|7|.. -> " + show { "abcdef".truncateCenter(7, "..") })
    println("trunc|日本語テキスト|8| -> " + show { "日本語テキスト".truncateCenter(8) })
    println("byte|abc -> " + "abc".byteSize())
    println("byte|日本語😀 -> " + "日本語😀".byteSize())
    println("byte|| -> " + "".byteSize())
    for ((s, n) in listOf("abc" to 2, "日本語" to 4, "日本語" to 100, "😀😀" to 5, "abc" to -1, "abc" to 0, "a\uFFfdb" to 4, "\uFFFD" to 3, "é" to 1, "abc" to 3, "😀" to 1, "😀" to 2, "😀" to 4)) {
        println("take|" + esc(s) + "|" + n + " -> " + show { s.takeBytes(n) })
    }

    println("NAT")
    val nats = listOf(
        "a" to "a", "a" to "A", "a" to "b", "b" to "a",
        "a1" to "a2", "a2" to "a1", "a1" to "a10", "a10" to "a1",
        "a01" to "a1", "a001" to "a1", "a1" to "a001",
        "a0" to "a00", "a00" to "a0", "a" to "a1", "a1" to "a",
        "1" to "a", "a" to "1", "1" to "2", "2" to "1",
        "01" to "1", "1" to "01",
        "a9999999999999999999999" to "a1",
        "a18446744073709551615" to "a18446744073709551616",
        "a18446744073709551616" to "a18446744073709551615",
        "a-1" to "a1", "a+1" to "a1", "a 1" to "a1",
        "a💩" to "a😀", "é" to "e", "É" to "é",
        "Straße" to "STRASSE", "İ" to "i", "ß" to "SS", "ẞ" to "ß",
        "x2y" to "x10y", "x2y" to "x02y", "abc10def" to "abc9def",
        "" to "", "" to "a", "a" to "", "a" to "A1", "A1" to "a1",
        "a\u0000b" to "a1b", "a.2" to "a2", "a 2" to "a1",
        "日本2" to "日本10", "日1" to "本1", "aİ" to "ai", "aΣ" to "aσ",
    )
    for ((x, y) in nats) println(esc(x) + "|" + esc(y) + " -> " + x.compareToCaseInsensitiveNaturalOrder(y).coerceIn(-1, 1))

    println("IMG")
    val files = listOf("dice.jxl", "fox.profile0.8bpc.yuv420.avif", "sample1.heif")
    for (f in files) {
        val bytes = File("server/src/test/resources/" + f).readBytes()
        println("file|" + f + "|" + bytes.take(12).joinToString(",") + " -> " + show { ImageUtil.findImageType(bytes.inputStream()) })
    }
    val magics = listOf(
        "jpeg" to byteArrayOf(-1, -40, -1, 0, 0, 0, 0, 0, 0, 0, 0, 0),
        "png" to byteArrayOf(-119, 80, 78, 71, 13, 10, 26, 10),
        "gif" to "GIF89a".toByteArray(),
        "riff" to "RIFFxxxxWEBP".toByteArray(),
        "avif" to byteArrayOf(0, 0, 0, 24, 102, 116, 121, 112, 97, 118, 105, 102),
        "avis" to byteArrayOf(0, 0, 0, 24, 102, 116, 121, 112, 97, 118, 105, 115),
        "isom" to byteArrayOf(0, 0, 0, 24, 102, 116, 121, 112, 105, 115, 111, 109),
        "heic" to byteArrayOf(0, 0, 0, 24, 102, 116, 121, 112, 104, 101, 105, 99),
        "mif1" to byteArrayOf(0, 0, 0, 24, 102, 116, 121, 112, 109, 105, 102, 49),
        "msf1" to byteArrayOf(0, 0, 0, 24, 102, 116, 121, 112, 109, 115, 102, 49),
        "heis" to byteArrayOf(0, 0, 0, 24, 102, 116, 121, 112, 104, 101, 105, 115),
        "hevc" to byteArrayOf(0, 0, 0, 24, 102, 116, 121, 112, 104, 101, 118, 99),
        "jxl2" to byteArrayOf(-1, 10),
        "jxl12" to byteArrayOf(0, 0, 0, 12, 74, 88, 76, 32, 13, 10, -121, 10),
        "shortjpeg" to byteArrayOf(-1, -40, -1),
        "short2" to byteArrayOf(-1, -40),
        "empty" to byteArrayOf(),
        "single" to byteArrayOf(-1),
        "ftypavif13" to byteArrayOf(0, 0, 0, 24, 102, 116, 121, 112, 97, 118, 105, 102, 1),
        "aviffe" to byteArrayOf(0, 0, 0, 24, 102, 116, 121, 112, 97, 118, 105, 101),
        "ftyp" to byteArrayOf(0, 0, 0, 24, 102, 116, 121, 112),
    )
    for ((n, b) in magics) println("magic|" + n + "|" + b.take(12).joinToString(",") + " -> " + show { ImageUtil.findImageType(b.inputStream()) })
    for (n in listOf("x.png", "x.PNG", "x.jpeg", "x.jpg", "x.jpe", "x.gif", "x.webp", "x.avif", "x.heif", "x.jxl", "x.bmp", "x.svg", "x.txt", "001", "x.png?x=1", "x.tar.gz", ".png", "x", "x.ico", "x.tiff", "x.tif", "x.xbm", "x.xpm", "x.jfif", "x.JPG", "dir/x.png", "x.PnG")) {
        println("name|" + n + " -> " + URLConnection.guessContentTypeFromName(n) + " / " + ImageUtil.isImage(n, null))
    }
}
main()