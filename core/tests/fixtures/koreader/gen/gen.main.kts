import eu.kanade.tachiyomi.util.lang.Hash
import suwayomi.tachidesk.manga.impl.ChapterDownloadHelper
import suwayomi.tachidesk.manga.impl.util.KoreaderHelper
import suwayomi.tachidesk.manga.model.dataclass.ChapterDataClass
import java.io.File
import java.io.FileInputStream
import kotlin.random.Random

val fixtureDir = File("rust/core/tests/fixtures/koreader")

fun esc(s: String?): String {
    if (s == null) return "null"
    val sb = StringBuilder()
    for (c in s) {
        if (c.code in 32..126 && c != '|' && c != '\\') sb.append(c) else sb.append("\\u%04x".format(c.code))
    }
    return sb.toString()
}

fun write(name: String, bytes: ByteArray) {
    File(fixtureDir, name).writeBytes(bytes)
}

write("empty.bin", ByteArray(0))
write("tiny.bin", "0123456789".toByteArray())
write("exact1024.bin", ByteArray(1024) { (it % 251).toByte() })
write("partial.bin", ByteArray(1524) { ((it * 37) % 256).toByte() })
write("random10000.bin", Random(0).nextBytes(10_000))
write("large.bin", ByteArray(70_000) { ((it * 17) % 256).toByte() })

for (name in listOf("empty.bin", "tiny.bin", "exact1024.bin", "partial.bin", "random10000.bin", "large.bin")) {
    val hash = FileInputStream(File(fixtureDir, name)).use { KoreaderHelper.hashContents(it) }
    println("HASH|$name|$hash")
}

fun chapter(name: String, number: Float, index: Int, scanlator: String?) =
    ChapterDataClass(
        id = 1,
        url = "/chapter",
        name = name,
        uploadDate = 0,
        chapterNumber = number,
        scanlator = scanlator,
        mangaId = 1,
        index = index,
        fetchedAt = 0,
        downloaded = false,
    )

data class Named(
    val title: String,
    val name: String,
    val number: String,
    val index: String,
    val scanlator: String?,
)

val names = listOf(
    Named("Manga", "Chapter 1", "1.0", "1", null),
    Named("  Manga  ", "  Chapter 1  ", "1.0", "1", null),
    Named("Manga", "Chapter 1.cbz", "1.0", "1", null),
    Named("Manga", "Chapter 1.CBZ", "1.0", "1", null),
    Named("Manga", "Chapter 1.cbz ", "1.0", "1", null),
    Named("Manga", "  ", "1.0", "1", null),
    Named("Manga", "", "2.5", "1", null),
    Named("Manga", "", "2.0", "1", null),
    Named("Manga", "", "-1.0", "7", null),
    Named("Manga", "   ", "-2.0", "7", null),
    Named("Manga", "Ch", "1.0", "1", "  Scan  "),
    Named("Manga", "Ch", "1.0", "1", "   "),
    Named("Manga", "Ch", "1.0", "1", ""),
    Named("Manga: A/B*C?D\"E<F>G|H\\I", "Ch: 1/2", "1.0", "1", "S/L"),
    Named(" .Manga. ", " .Chapter. ", "1.0", "1", null),
    Named("...", "...", "1.0", "1", null),
    Named("日本語 漫画", "第1話 😀", "1.0", "1", null),
    Named("Manga", "Chapter 😀😀", "1.0", "1", "スキャン"),
    Named("a".repeat(300), "b".repeat(300), "1.0", "1", "c".repeat(300)),
    Named("Manga", "Chapter 1", "0.0", "1", null),
    Named("Manga", "Chapter 1", "-1.0", "1", null),
    Named("Manga", "Chapter 1", "1.5", "1", null),
    Named("Manga", "Chapter 1", "1.0000001", "1", null),
    Named("Manga", "Chapter 1", "10000000.0", "1", null),
    Named("Manga", "Chapter 1", "0.001", "1", null),
    Named("Manga", "Chapter 1", "0.0001", "1", null),
    Named("Manga", "Chapter 1", "1.2345679", "1", null),
    Named("Manga", "Chapter 1", "340282350000000000000000000000000000000.0", "1", null),
    Named("Manga", "", "10000000.0", "1", null),
    Named("Manga", "", "0.001", "1", null),
    Named("Manga", "", "0.0001", "1", null),
    Named("Manga", "", "1.2345679", "1", null),
    Named("Manga", "", "340282350000000000000000000000000000000.0", "1", null),
    Named("Manga", "", "123456.789", "1", null),
    Named("Manga", "", "0.0000001", "1", null),
    Named(" \u001cManga\u001d ", "\u001cChapter\u001d", "1.0", "1", " \u001cScan\u001d "),
    Named("\u0085Manga\u0085", "\u0085Chapter\u0085", "1.0", "1", null),
    Named("Manga\u0000", "Chapter\u0000", "1.0", "1", "\u0000"),
    Named("Manga\u0085", "Chapter\u0085", "1.0", "1", " "),
)

for (case in names) {
    val ch = chapter(case.name, case.number.toFloat(), case.index.toInt(), case.scanlator)
    val fileName =
        try {
            ChapterDownloadHelper.getCbzFileName(case.title, ch)
        } catch (e: Throwable) {
            "THROW " + e::class.simpleName
        }
    val hash = if (fileName.startsWith("THROW")) "null" else Hash.md5(fileName)
    println(
        "NAME|${esc(case.title)}|${esc(case.name)}|${case.number}|${case.index}|" +
            "${esc(case.scanlator)}|${esc(fileName)}|$hash",
    )
}

val ints = listOf(
    "", " ", "0", "-0", "+0", "1", "-1", "+1", "2147483647", "2147483648",
    "-2147483648", "-2147483649", " 1", "1 ", "1.0", "1e3", "٠", "١٢", "１２",
    "½", "𝟙", "NaN", "Infinity", "-", "+", "--1", "++1", "00012", "-00012",
)
for (input in ints) {
    println("INT|${esc(input)}|${input.toIntOrNull()?.toString() ?: "null"}")
}