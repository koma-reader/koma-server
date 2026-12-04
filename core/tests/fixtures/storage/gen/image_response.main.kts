import libcore.net.MimeUtils
import suwayomi.tachidesk.manga.impl.util.storage.ImageResponse
import java.io.File
import java.nio.file.Files

val fixtureRoot = File("tests/fixtures/storage")
val imageDir = File(fixtureRoot, "images")
val genDir = File(fixtureRoot, "gen")
imageDir.mkdirs()
genDir.mkdirs()

fun rustString(value: String): String {
    val sb = StringBuilder("\"")
    value.codePoints().forEach { cp ->
        when {
            cp == '"'.code -> sb.append("\\\"")
            cp == '\\'.code -> sb.append("\\\\")
            cp == '\n'.code -> sb.append("\\n")
            cp == '\r'.code -> sb.append("\\r")
            cp == '\t'.code -> sb.append("\\t")
            cp < 32 || cp > 126 -> sb.append("\\u{").append(cp.toString(16)).append("}")
            else -> sb.appendCodePoint(cp)
        }
    }
    return sb.append('"').toString()
}

fun rustOption(value: String?): String = value?.let { "Some(${rustString(it)})" } ?: "None"

val fixtures = linkedMapOf(
    "jpeg.bin" to byteArrayOf(0xFF.toByte(), 0xD8.toByte(), 0xFF.toByte(), 0xE0.toByte(), 1, 2, 3, 4),
    "png.bin" to byteArrayOf(0x89.toByte(), 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 5, 6),
    "gif.bin" to "GIF89a-bytes".toByteArray(),
    "webp.bin" to "RIFFxxxxWEBPpayload".toByteArray(),
    "unknown.bin" to "not-an-image".toByteArray(),
    "empty.bin" to byteArrayOf(),
)
fixtures.forEach { (name, bytes) -> File(imageDir, name).writeBytes(bytes) }

val mimes = listOf(
    "image/jpeg",
    "IMAGE/JPEG",
    "image/png",
    "image/bmp",
    "image/svg+xml",
    "image/x-icon",
    "image/ico",
    "image/tiff",
    "image/webp",
    "image/avif",
    "image/jxl",
    "image/heif",
    "text/plain",
    "image/unknown",
    null,
)

val temp = Files.createTempDirectory("imagegen").toFile()
val saveCases = mutableListOf<String>()
for ((fixture, bytes) in fixtures) {
    for (mime in mimes) {
        val file = File(temp, "save-${fixture}-${mime.hashCode()}")
        file.delete()
        val (savedPath, outputMime) = ImageResponse.saveImage(file.absolutePath, bytes.inputStream(), mime)
        val extension = savedPath.substringAfterLast('.')
        saveCases.add(
            "    SaveImageCase { fixture: ${rustString(fixture)}, mime: ${rustOption(mime)}, " +
                "extension: ${rustString(extension)}, output_mime: ${rustString(outputMime)} },",
        )
    }
}

val findInputs = listOf(
    listOf("1.webp" to false),
    listOf("1.bmp" to false),
    listOf("1.tmp" to false, "1.png" to false),
    listOf("1.tmp" to false),
    listOf("10.jpg" to false, "1-cover.jpg" to false),
    listOf("1.jpg" to true, "1.png" to false),
    listOf("1.jpeg" to false, "1.jpg" to false),
    listOf("1.jpeg" to false),
    listOf("1.avif" to false, "1.png" to false),
    listOf("1.unknown" to false),
    listOf("1.jpg.tmp" to false),
    emptyList(),
)
val findCases = mutableListOf<String>()
for (entries in findInputs) {
    val dir = Files.createTempDirectory("findgen").toFile()
    for ((name, isDir) in entries) {
        val file = File(dir, name)
        if (isDir) file.mkdirs() else file.writeText("image")
    }
    val expected = ImageResponse.findFileNameStartingWith(dir.absolutePath, "1")
    val name = expected?.substringAfterLast('/')
    val entriesText = entries.joinToString(", ") { "(${rustString(it.first)}, ${it.second})" }
    findCases.add(
        "    FindCase { entries: &[$entriesText], target: \"1\", expected: ${rustOption(name)} },",
    )
}

val cachedCases = mutableListOf<String>()
for ((cachedName, filePathName) in listOf(
    "1.jpg" to "1",
    "1.tmp" to "1",
    "cover.png" to "cover",
    "1.webp" to "1",
)) {
    val dir = Files.createTempDirectory("cachedgen").toFile()
    File(dir, cachedName).writeText("image")
    val cachedPath = "${dir.absolutePath}/$cachedName"
    val filePath = "${dir.absolutePath}/$filePathName"
    val (_, mime) = ImageResponse.getCachedImageResponse(cachedPath, filePath)
    cachedCases.add(
        "    CachedCase { cached: ${rustString(cachedName)}, file_path: ${rustString(filePathName)}, " +
            "mime: ${rustString(mime)} },",
    )
}

val mimeField = MimeUtils::class.java.getDeclaredField("mimeTypeToExtensionMap")
mimeField.setAccessible(true)
@Suppress("UNCHECKED_CAST")
val mimeMap = mimeField.get(null) as Map<String, String>
val mimeCases = mimeMap.entries
    .filter { it.key.startsWith("image/") }
    .sortedBy { it.key }
    .joinToString("\n") { "    (${rustString(it.key)}, Some(${rustString(it.value)}))," }

val out = StringBuilder()
out.append("pub struct SaveImageCase {\n")
out.append("    pub fixture: &'static str,\n")
out.append("    pub mime: Option<&'static str>,\n")
out.append("    pub extension: &'static str,\n")
out.append("    pub output_mime: &'static str,\n")
out.append("}\n\n")
out.append("pub const SAVE_IMAGE_CASES: &[SaveImageCase] = &[\n")
saveCases.forEach { out.append(it).append('\n') }
out.append("];\n\n")
out.append("pub struct FindCase {\n")
out.append("    pub entries: &'static [(&'static str, bool)],\n")
out.append("    pub target: &'static str,\n")
out.append("    pub expected: Option<&'static str>,\n")
out.append("}\n\n")
out.append("pub const FIND_CASES: &[FindCase] = &[\n")
findCases.forEach { out.append(it).append('\n') }
out.append("];\n\n")
out.append("pub struct CachedCase {\n")
out.append("    pub cached: &'static str,\n")
out.append("    pub file_path: &'static str,\n")
out.append("    pub mime: &'static str,\n")
out.append("}\n\n")
out.append("pub const CACHED_CASES: &[CachedCase] = &[\n")
cachedCases.forEach { out.append(it).append('\n') }
out.append("];\n\n")
out.append("pub const MIME_EXTENSION_CASES: &[(&str, Option<&str>)] = &[\n")
out.append(mimeCases).append('\n')
out.append("    (\"image/unknown\", None),\n")
out.append("    (\"text/plain\", None),\n")
out.append("    (\"\", None),\n")
out.append("];\n")

File(genDir, "image_cases.rs").writeText(out.toString())
println("wrote ${saveCases.size} save, ${findCases.size} find, ${cachedCases.size} cached, ${mimeMap.size} mime cases")
