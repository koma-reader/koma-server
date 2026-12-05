import libcore.net.MimeUtils
import java.io.File

fun cp(vararg p: Int): String = String(p, 0, p.size)

fun lit(s: String): String = "\"" + s.replace("\\", "\\\\").replace("\"", "\\\"") + "\""

fun grp(n: Int): String {
    if (n == Int.MIN_VALUE) return "-2_147_483_648"
    val digits = Math.abs(n).toString()
    val sb2 = StringBuilder()
    for ((i, c) in digits.withIndex()) {
        if (i > 0 && (digits.length - i) % 3 == 0) sb2.append('_')
        sb2.append(c)
    }
    return (if (n < 0) "-" else "") + sb2.toString()
}

fun rsOpt(s: String?): String = if (s == null) "None" else "Some(" + lit(s) + ")"

val pageNameCases = listOf(
    0 to 0, 0 to 1, 0 to 9, 0 to 98, 0 to 99, 0 to 100, 0 to 998, 0 to 999,
    0 to 1000, 1 to 12345, 999 to 1000, 4 to 5, 0 to 10000, 12 to 123456789,
    -1 to 1, -2 to 0, -5 to 10, -100 to 50, 0 to -1, 0 to -100, 0 to Int.MIN_VALUE,
    Int.MAX_VALUE to 0, Int.MAX_VALUE to Int.MAX_VALUE, Int.MIN_VALUE to 0, 9 to 0
)

val mimeExtensions = listOf(
    "jpg", "JPG", "jpeg", "png", "PNG", "webp", "gif", "avif", "jxl", "heic", "bmp",
    "tiff", "svg", "xyz", "", "cbz", "zip", "gz", "Jpg", "x.y", "cur", "psd"
)

val extensionNames = listOf(
    "001.png", "noext", "dir.x/file", "a.", "a..b", ".hidden", "U" + cp(0xDC) + "n" + cp(0xEF) + ".WEBP",
    cp(0x1F600) + ".jpg", "a.b.c", "trailing."
)

val sortNames = listOf(
    cp(0x1F600) + ".png", cp(0xE000) + ".png", cp(0xFF01) + ".png", "a.png", "B.png", "10.png", "2.png",
    cp(0xE9) + ".png", cp(0xFF) + ".png", "Z", "", "001.png", "001.jpg", "nested/002.png", "a b.png",
    cp(0x10000) + ".png"
)

val sb = StringBuilder()
sb.append("pub const PAGE_NAME_CASES: &[(i32, i32, &str)] = &[\n")
for ((index, count) in pageNameCases) {
    sb.append("    (" + grp(index) + ", " + grp(count) + ", " + lit(suwayomi.tachidesk.manga.impl.Page.getPageName(index, count)) + "),\n")
}
sb.append("];\n\n")
sb.append("pub const MIME_CASES: &[(&str, Option<&str>)] = &[\n")
for (ext in mimeExtensions) {
    sb.append("    (" + lit(ext) + ", " + rsOpt(MimeUtils.guessMimeTypeFromExtension(ext)) + "),\n")
}
sb.append("];\n\n")
sb.append("pub const EXTENSION_CASES: &[(&str, &str, &str)] = &[\n")
for (name in extensionNames) {
    sb.append("    (" + lit(name) + ", " + lit(File(name).extension) + ", " + lit(name.substringAfterLast(".")) + "),\n")
}
sb.append("];\n\n")
sb.append("pub const SORT_INPUT: &[&str] = &[\n")
for (name in sortNames) sb.append("    " + lit(name) + ",\n")
sb.append("];\n\n")
sb.append("pub const SORT_EXPECTED: &[&str] = &[\n")
for (name in sortNames.sorted()) sb.append("    " + lit(name) + ",\n")
sb.append("];\n")
File("D:/wt/suwa-pages/rust/core/tests/fixtures/pages/gen/page_cases.rs").writeText(sb.toString())
println("wrote " + sb.length)
