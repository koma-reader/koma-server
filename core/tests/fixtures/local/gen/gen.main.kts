import eu.kanade.tachiyomi.source.local.LocalSource
import eu.kanade.tachiyomi.source.local.filter.OrderBy
import eu.kanade.tachiyomi.source.local.image.LocalCoverManager
import eu.kanade.tachiyomi.source.local.io.LocalSourceFileSystem
import eu.kanade.tachiyomi.source.model.FilterList
import eu.kanade.tachiyomi.source.model.SChapterImpl
import eu.kanade.tachiyomi.source.model.SMangaImpl
import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.Json
import nl.adaptivity.xmlutil.XmlDeclMode
import nl.adaptivity.xmlutil.core.XmlVersion
import nl.adaptivity.xmlutil.serialization.XML
import org.apache.commons.compress.archivers.zip.ZipArchiveEntry
import org.apache.commons.compress.archivers.zip.ZipArchiveOutputStream
import org.koin.core.context.startKoin
import org.koin.dsl.module
import suwayomi.tachidesk.server.ApplicationDirs
import suwayomi.tachidesk.server.ServerConfig
import suwayomi.tachidesk.server.util.ConfigTypeRegistration
import xyz.nulldev.ts.config.GlobalConfigManager
import java.io.ByteArrayOutputStream
import java.io.File
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.util.zip.CRC32

val fixtureRoot = File("tests/fixtures/local")
val library = File(fixtureRoot, "library")
val genDir = File(fixtureRoot, "gen")
genDir.mkdirs()
library.deleteRecursively()
library.mkdirs()

val PNG = byteArrayOf(
    0x89.toByte(), 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A,
    0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01,
    0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4.toByte(), 0x89.toByte(),
    0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54,
    0x78, 0xDA.toByte(), 0x63, 0xFC.toByte(), 0xFF.toByte(), 0xFF.toByte(), 0xFF.toByte(),
    0x03, 0x00, 0x05, 0x00, 0x01, 0xA5.toByte(), 0xF6.toByte(), 0x45, 0x40,
    0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44,
    0xAE.toByte(), 0x42, 0x60, 0x82.toByte(),
)

fun image(marker: String): ByteArray = PNG + marker.toByteArray(Charsets.UTF_8)

fun writeFile(path: File, bytes: ByteArray) {
    path.parentFile.mkdirs()
    path.writeBytes(bytes)
}

fun writeText(path: File, text: String) = writeFile(path, text.toByteArray(Charsets.UTF_8))

fun writeZip(file: File, entries: List<Pair<String, ByteArray>>) {
    file.parentFile.mkdirs()
    ZipArchiveOutputStream(file).use { zip ->
        entries.forEach { (name, bytes) ->
            val entry = object : ZipArchiveEntry(name) {
                init {
                    setPlatform(ZipArchiveEntry.PLATFORM_UNIX)
                }
            }
            zip.putArchiveEntry(entry)
            zip.write(bytes)
            zip.closeArchiveEntry()
        }
    }
}

fun crc32(bytes: ByteArray): Long {
    val crc = CRC32()
    crc.update(bytes)
    return crc.value
}

fun le16(buffer: ByteArray, offset: Int, value: Int) {
    buffer[offset] = (value and 0xFF).toByte()
    buffer[offset + 1] = ((value shr 8) and 0xFF).toByte()
}

fun rarBlock(type: Int, flags: Int, body: ByteArray): ByteArray {
    val size = 7 + body.size
    val head = ByteArray(5 + body.size)
    head[0] = type.toByte()
    le16(head, 1, flags)
    le16(head, 3, size)
    body.copyInto(head, 5)
    val out = ByteArray(2 + head.size)
    le16(out, 0, (crc32(head) and 0xFFFF).toInt())
    head.copyInto(out, 2)
    return out
}

fun rarFileHeader(name: String, data: ByteArray): ByteArray {
    val nameBytes = name.toByteArray(Charsets.UTF_8)
    val body = ByteBuffer.allocate(25 + nameBytes.size).order(ByteOrder.LITTLE_ENDIAN)
    body.putInt(data.size)
    body.putInt(data.size)
    body.put(2)
    body.putInt((crc32(data) and 0xFFFFFFFFL).toInt())
    body.putInt(0)
    body.put(20)
    body.put(0x30)
    body.putShort(nameBytes.size.toShort())
    body.putInt(0x20)
    body.put(nameBytes)
    return rarBlock(0x74, 0, body.array()) + data
}

fun writeRar(file: File, entries: List<Pair<String, ByteArray>>) {
    val out = ByteArrayOutputStream()
    out.write(byteArrayOf(0x52, 0x61, 0x72, 0x21, 0x1A, 0x07, 0x00))
    out.write(rarBlock(0x73, 0, ByteArray(6)))
    entries.forEach { (name, bytes) -> out.write(rarFileHeader(name, bytes)) }
    writeFile(file, out.toByteArray())
}

fun chapterCbz(path: File, marker: String) {
    writeZip(path, listOf("001.png" to image(marker), "002.png" to image("$marker-b")))
}

fun writeEpub(file: File, title: String, publisher: String, date: String) {
    val packageXml = """
        <package>
          <metadata>
            <dc:title>$title</dc:title>
            <dc:publisher>$publisher</dc:publisher>
            <dc:creator>Creator Ω</dc:creator>
            <dc:date>$date</dc:date>
          </metadata>
          <manifest>
            <item id="p1" href="text/p1.xhtml" media-type="application/xhtml+xml" />
            <item id="p2" href="text/p2.xhtml" media-type="application/xhtml+xml" />
          </manifest>
          <spine><itemref idref="p1" /><itemref idref="p2" /></spine>
        </package>
    """.trimIndent()
    writeZip(
        file,
        listOf(
            "META-INF/container.xml" to
                """<container><rootfiles><rootfile full-path="OPS/book.opf" /></rootfiles></container>""".toByteArray(),
            "OPS/book.opf" to packageXml.toByteArray(),
            "OPS/text/p1.xhtml" to """<html><body><img src="../images/z.jpg" /></body></html>""".toByteArray(),
            "OPS/text/p2.xhtml" to """<html><body><img src="../images/a.jpg" /></body></html>""".toByteArray(),
            "OPS/images/z.jpg" to image("epub-z"),
            "OPS/images/a.jpg" to image("epub-a"),
            "OPS/images/unused.png" to image("epub-unused"),
        ),
    )
}

fun copyTree(source: File, target: File) {
    source.copyRecursively(target, overwrite = true)
}

copyTree(File("../app-cases/fixtures/local/Fixture A"), File(library, "Fixture A"))
copyTree(File("../app-cases/fixtures/local/Fixture B"), File(library, "Fixture B"))
File(library, "Fixture A").listFiles()!!.filter { it.extension == "cbz" }.forEach { it.delete() }
File(library, "Fixture B").listFiles()!!.filter { it.extension == "cbz" }.forEach { it.delete() }
chapterCbz(File(library, "Fixture A/Chapter 1.cbz"), "fixture-a-c1")
chapterCbz(File(library, "Fixture A/Chapter 2.cbz"), "fixture-a-c2")
chapterCbz(File(library, "Fixture A/Chapter 3.cbz"), "fixture-a-c3")
chapterCbz(File(library, "Fixture B/Chapter 1.cbz"), "fixture-b-c1")

chapterCbz(File(library, "Alpha 2/Chapter 2.cbz"), "alpha2-c2")
chapterCbz(File(library, "Alpha 2/Chapter 10.cbz"), "alpha2-c10")
chapterCbz(File(library, "Alpha 2/Chapter 1.5.cbz"), "alpha2-c1.5")
chapterCbz(File(library, "Alpha 2/Chapter 1 extras.cbz"), "alpha2-c1e")
chapterCbz(File(library, "Alpha 2/Chapter -3.cbz"), "alpha2-neg")
chapterCbz(File(library, "Alpha 2/Chapter 999999999999999999999999999999.cbz"), "alpha2-huge")
chapterCbz(File(library, "Alpha 2/Chapter 1.234567890123456789.cbz"), "alpha2-precise")

writeText(File(library, "ALPHA 1/note.txt"), "no chapters here")
writeText(File(library, "alpha 10/note.txt"), "no chapters here")
writeText(File(library, "Empty Manga/note.txt"), "empty")

val mixed = File(library, "Mixed Pages/Chapter 1")
writeFile(File(mixed, "10.png"), image("mixed-10"))
writeFile(File(mixed, "2.png"), image("mixed-2"))
writeFile(File(mixed, "a10.png"), image("mixed-a10"))
writeFile(File(mixed, "a2.png"), image("mixed-a2"))
writeFile(File(mixed, "B.png"), image("mixed-B"))
writeFile(File(mixed, "b.png"), image("mixed-b"))
writeFile(File(mixed, "A.JPG"), image("mixed-A"))
writeFile(File(mixed, "Ω.png"), image("mixed-omega"))
writeFile(File(mixed, "noext"), image("mixed-noext"))
writeFile(File(mixed, "ignore.txt"), "text".toByteArray())
writeFile(File(mixed, "sub/x.png"), image("mixed-sub"))

writeZip(
    File(library, "Zip Pages/Chapter 1.zip"),
    listOf(
        "b.png" to image("zip-b"),
        "010.jpg" to image("zip-010"),
        "2.jpg" to image("zip-2"),
        "001.txt" to "text".toByteArray(),
        "A.JPG" to image("zip-A"),
        "noext" to image("zip-noext"),
        "magic.bin" to image("zip-magic"),
        "sub/x.png" to image("zip-sub"),
        "zzz" to "text".toByteArray(),
    ),
)

writeEpub(File(library, "Epub/Chapter 1.epub"), "Episode 7 Ω", "Pub 🎌", "2020-01-02T03:04:05+0000")
writeEpub(File(library, "Epub/Chapter 2.epub"), "Episode 8", "", "2021-02-03T04:05:06+0130")

val comicInfo = """
<ComicInfo xmlns:ty="http://www.w3.org/2001/XMLSchema">
  <Title>T</Title>
  <Series>Séries Ω</Series>
  <Number>3</Number>
  <Summary>Résumé 🎌</Summary>
  <Writer>Writer A, Writer B</Writer>
  <Penciller>Pen A,Pen B</Penciller>
  <Inker>Ink A</Inker>
  <Colorist>Col A</Colorist>
  <Letterer>Let A</Letterer>
  <CoverArtist>Cover A</CoverArtist>
  <Genre> Action ,  Drama </Genre>
  <Tags> Tag1 , Tag2 </Tags>
  <ty:PublishingStatusTachiyomi>Completed</ty:PublishingStatusTachiyomi>
  <ty:Categories>Cat1, Cat2</ty:Categories>
</ComicInfo>
""".trimIndent()
writeText(File(library, "Metadata/ComicInfo.xml"), comicInfo)
chapterCbz(File(library, "Metadata/Chapter 1.cbz"), "meta-c1")

writeText(
    File(library, "Legacy/details.json"),
    """{"title":"Legacy Title Ω","author":"A","artist":"B","description":"D","genre":["G1","G2"],"status":2,"unknown":true}""",
)
chapterCbz(File(library, "Legacy/Chapter 1.cbz"), "legacy-c1")

writeText(File(library, "Invalid JSON/details.json"), "{not json")
chapterCbz(File(library, "Invalid JSON/Chapter 1.cbz"), "invalid-c1")

writeText(File(library, "Noxml/.noxml"), "")
writeZip(
    File(library, "Noxml/Chapter 1.cbz"),
    listOf("ComicInfo.xml" to comicInfo.toByteArray(), "001.png" to image("noxml-c1")),
)

chapterCbz(File(library, "Archive Meta/Chapter 1.cbz"), "archive-c1")
writeZip(
    File(library, "Archive Meta/Chapter 1.cbz"),
    listOf("ComicInfo.xml" to comicInfo.toByteArray(), "001.png" to image("archive-c1")),
)

chapterCbz(File(library, "Cover Update/Chapter 1.cbz"), "cover-update")
writeText(File(library, "Cover Edge/cover.txt"), "not an image")
writeFile(File(library, "Cover Edge/cover"), image("cover-edge"))
chapterCbz(File(library, "Cover Edge/Chapter 1.cbz"), "cover-edge-c1")

chapterCbz(File(library, "Unicode Ω 漫画 🎌/Chapter 1.cbz"), "unicode-c1")

chapterCbz(File(library, "Zeta/Chapter 1.cbz"), "zeta-c1")
chapterCbz(File(library, "Zeta/Chapter 1 extras.cbz"), "zeta-c1e")
chapterCbz(File(library, "Zeta/chapter 1 fixed.cbz"), "zeta-c1f")

writeText(File(library, "Format/note.txt"), "text")
writeRar(
    File(library, "Rar/Chapter 1.cbr"),
    listOf("010.png" to image("rar-010"), "2.png" to image("rar-2"), "001.txt" to "text".toByteArray()),
)
writeFile(File(library, "Rar/cover.png"), image("rar-cover"))

writeText(File(library, ".hidden file.txt"), "hidden")
chapterCbz(File(library, ".hidden manga/Chapter 1.cbz"), "hidden-c1")

fun allPaths(root: File): List<File> {
    val paths = mutableListOf<File>()
    fun walk(file: File) {
        file.listFiles()?.forEach { child ->
            paths.add(child)
            if (child.isDirectory) walk(child)
        }
    }
    walk(root)
    return paths.sortedBy { it.relativeTo(root).invariantSeparatorsPath }
}

val MTIME_BASE = 4102444800000L

fun applyMtimes(root: File) {
    allPaths(root).forEachIndexed { index, file ->
        file.setLastModified(MTIME_BASE + index * 1000L)
    }
}

applyMtimes(library)

val workRoot = File(System.getProperty("java.io.tmpdir"), "suwayomi-local-gen-${ProcessHandle.current().pid()}")
workRoot.deleteRecursively()
workRoot.mkdirs()
val bootstrapRoot = File(workRoot, "bootstrap")
File(bootstrapRoot, "local").mkdirs()
System.setProperty("suwayomi.tachidesk.config.server.rootDir", bootstrapRoot.absolutePath)
ConfigTypeRegistration.registerCustomTypes()
GlobalConfigManager.registerModules(ServerConfig.register { GlobalConfigManager.config })
val applicationDirs = ApplicationDirs(bootstrapRoot.absolutePath)
startKoin {
    modules(
        module {
            single<ApplicationDirs> { applicationDirs }
            single<Json> {
                Json {
                    ignoreUnknownKeys = true
                    explicitNulls = false
                }
            }
            single<XML> {
                XML.v1 {
                    policy {
                        ignoreUnknownChildren()
                        autoPolymorphic = true
                    }
                    xmlDeclMode = XmlDeclMode.Charset
                    xmlVersion = XmlVersion.XML10
                    setIndent(2)
                }
            }
        },
    )
}

fun freshRoot(tag: String): File {
    val root = File(workRoot, tag)
    val local = File(root, "local")
    local.deleteRecursively()
    copyTree(library, local)
    applyMtimes(local)
    return root
}

fun newSource(root: File): Pair<LocalSource, File> {
    val dirs = ApplicationDirs(root.absolutePath)
    val fileSystem = LocalSourceFileSystem(dirs)
    return LocalSource(fileSystem, LocalCoverManager(fileSystem)) to File(root, "local")
}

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

fun grouped(value: Long): String =
    if (value < 0) "-" + grouped(-value) else value.toString().reversed().chunked(3).joinToString("_").reversed()

fun rustOption(value: String?): String = value?.let { "Some(${rustString(it)})" } ?: "None"

fun hex(bytes: ByteArray): String = bytes.joinToString("") { "%02x".format(it.toInt() and 0xFF) }

fun rel(root: File, path: File): String = path.relativeTo(root).invariantSeparatorsPath

val out = StringBuilder()
out.append("pub struct ExpectedManga {\n")
out.append("    pub title: &'static str,\n    pub url: &'static str,\n")
out.append("    pub thumbnail: Option<&'static str>,\n    pub author: Option<&'static str>,\n")
out.append("    pub artist: Option<&'static str>,\n    pub description: Option<&'static str>,\n")
out.append("    pub genre: Option<&'static str>,\n    pub status: i32,\n}\n\n")
out.append("pub struct SearchCase {\n")
out.append("    pub name: &'static str,\n    pub filter: &'static str,\n    pub query: &'static str,\n")
out.append("    pub has_next_page: bool,\n    pub mangas: &'static [ExpectedManga],\n}\n\n")

fun expectedManga(manga: SMangaImpl, root: File): String {
    val thumbnail = manga.thumbnail_url?.let { rel(root, File(it)) }
    return "ExpectedManga { title: ${rustString(manga.title)}, url: ${rustString(manga.url)}, " +
        "thumbnail: ${rustOption(thumbnail)}, author: ${rustOption(manga.author)}, " +
        "artist: ${rustOption(manga.artist)}, description: ${rustOption(manga.description)}, " +
        "genre: ${rustOption(manga.genre)}, status: ${manga.status} }"
}

val searchCases = mutableListOf<String>()

fun recordSearch(
    name: String,
    filterName: String,
    filters: FilterList,
    query: String,
    latest: Boolean,
) {
    val root = freshRoot("search-$name")
    val (source, local) = newSource(root)
    val page = runBlocking {
        if (latest) source.getLatestUpdates(1) else source.getSearchManga(1, query, filters)
    }
    val mangas = page.mangas.map { expectedManga(it as SMangaImpl, local) }
    searchCases.add(
        "SearchCase { name: ${rustString(name)}, filter: ${rustString(filterName)}, " +
            "query: ${rustString(query)}, has_next_page: ${page.hasNextPage}, " +
            "mangas: &[${mangas.joinToString(", ")}] }",
    )
}

recordSearch("popular_asc", "popular_asc", FilterList(OrderBy.Popular()), "", false)
recordSearch("latest_update", "latest", FilterList(OrderBy.Latest()), "", true)
recordSearch("latest_explicit", "latest", FilterList(OrderBy.Latest()), "", false)
recordSearch(
    "popular_desc",
    "popular_desc",
    FilterList(OrderBy.Popular().also { it.state = eu.kanade.tachiyomi.source.model.Filter.Sort.Selection(0, false) }),
    "",
    false,
)
recordSearch("query_a", "popular_asc", FilterList(OrderBy.Popular()), "a", false)
recordSearch("query_omega", "popular_asc", FilterList(OrderBy.Popular()), "Ω", false)
recordSearch("query_empty_name", "popular_asc", FilterList(OrderBy.Popular()), "  ", false)

out.append("pub const SEARCH_CASES: &[SearchCase] = &[\n")
searchCases.forEach { out.append("    $it,\n") }
out.append("];\n\n")

val mangaNames = library.listFiles()!!.filter { it.isDirectory && !it.name.startsWith('.') }
    .map { it.name }
    .sorted()

out.append("pub struct ExpectedChapter {\n")
out.append("    pub url: &'static str,\n    pub name: &'static str,\n")
out.append("    pub chapter_number_bits: u32,\n    pub date_upload: i64,\n")
out.append("    pub scanlator: Option<&'static str>,\n}\n\n")
out.append("pub struct ChapterCase {\n    pub manga_url: &'static str,\n")
out.append("    pub chapters: &'static [ExpectedChapter],\n}\n\n")
out.append("pub const CHAPTER_CASES: &[ChapterCase] = &[\n")
val chapterRoot = freshRoot("chapters")
run {
    val (source, _) = newSource(chapterRoot)
    mangaNames.forEach { name ->
        val manga = SMangaImpl()
        manga.url = name
        manga.title = name
        val update = runBlocking { source.getMangaUpdate(manga, emptyList(), false, true) }
        out.append("    ChapterCase { manga_url: ${rustString(name)}, chapters: &[\n")
        update.chapters.forEach { chapter ->
            val c = chapter as SChapterImpl
            out.append(
                "        ExpectedChapter { url: ${rustString(c.url)}, name: ${rustString(c.name)}, " +
                    "chapter_number_bits: ${grouped(java.lang.Float.floatToIntBits(c.chapter_number).toLong() and 0xFFFFFFFFL)}u32, " +
                    "date_upload: ${grouped(c.date_upload)}i64, scanlator: ${rustOption(c.scanlator)} },\n",
            )
        }
        out.append("    ] },\n")
    }
}
out.append("];\n\n")

val pageUrls = listOf(
    "Mixed Pages/Chapter 1",
    "Zip Pages/Chapter 1.zip",
    "Epub/Chapter 1.epub",
    "Epub/Chapter 2.epub",
    "Fixture A/Chapter 1.cbz",
    "Fixture A/Chapter 2.cbz",
    "Alpha 2/Chapter 10.cbz",
    "Zeta/Chapter 1.cbz",
    "Format/note.txt",
    "Format/missing.cbz",
)

out.append("pub struct PageCase {\n")
out.append("    pub chapter_url: &'static str,\n")
out.append("    pub error: Option<&'static str>,\n")
out.append("    pub pages: &'static [(usize, &'static str, &'static str)],\n}\n\n")
out.append("pub const PAGE_CASES: &[PageCase] = &[\n")
run {
    val root = freshRoot("pages")
    val (source, _) = newSource(root)
    pageUrls.forEach { chapterUrl ->
        val chapter = SChapterImpl()
        val mangaUrl = chapterUrl.substringBefore('/')
        chapter.url = chapterUrl
        chapter.name = chapterUrl.substringAfterLast('/')
        val pages = try {
            runBlocking { source.getPageList(chapter) }
        } catch (e: Throwable) {
            out.append(
                "    PageCase { chapter_url: ${rustString(chapterUrl)}, " +
                    "error: Some(${rustString(e.message ?: e::class.simpleName ?: "error")}), pages: &[] },\n",
            )
            return@forEach
        }
        val rendered = pages.map { page ->
            val imageUrl = page.imageUrl
            val url = if (imageUrl != null) imageUrl.removePrefix(applicationDirs.localMangaRoot + "/") else ""
            val bytes = if (imageUrl != null) {
                File(library, url).readBytes()
            } else {
                val reader = page as eu.kanade.tachiyomi.source.local.loader.ReaderPage
                reader.stream!!.invoke().use { it.readBytes() }
            }
            "(${page.index}usize, ${rustString(url)}, ${rustString(hex(bytes))})"
        }
        out.append(
            "    PageCase { chapter_url: ${rustString(chapterUrl)}, error: None, " +
                "pages: &[${rendered.joinToString(", ")}] },\n",
        )
    }
}
out.append("];\n\n")

val detailNames = listOf("Metadata", "Legacy", "Invalid JSON", "Noxml", "Archive Meta", "Fixture A", "Epub")

out.append("pub struct DetailCase {\n")
out.append("    pub manga_url: &'static str,\n    pub manga: ExpectedManga,\n")
out.append("    pub files_after: &'static [&'static str],\n}\n\n")
out.append("pub const DETAIL_CASES: &[DetailCase] = &[\n")
run {
    val root = freshRoot("details")
    val (source, local) = newSource(root)
    detailNames.forEach { name ->
        val manga = SMangaImpl()
        manga.url = name
        manga.title = name
        val update = runBlocking { source.getMangaUpdate(manga, emptyList(), true, false) }
        val result = update.manga as SMangaImpl
        val files = File(local, name).listFiles()!!.map { it.name }.sorted()
        out.append(
            "    DetailCase { manga_url: ${rustString(name)}, " +
                "manga: ${expectedManga(result, local)}, " +
                "files_after: &[${files.joinToString(", ") { rustString(it) }}] },\n",
        )
    }
}
out.append("];\n\n")

out.append("pub struct SearchFileCase {\n")
out.append("    pub manga_url: &'static str,\n")
out.append("    pub files: &'static [&'static str],\n")
out.append("    pub cover_hex: Option<&'static str>,\n}\n\n")
out.append("pub const SEARCH_FILES: &[SearchFileCase] = &[\n")
run {
    val root = freshRoot("search-files")
    val (source, local) = newSource(root)
    runBlocking { source.getSearchManga(1, "", FilterList(OrderBy.Popular())) }
    mangaNames.forEach { name ->
        val files = File(local, name).listFiles()!!.map { it.name }.sorted()
        val cover = File(local, "$name/cover.jpg")
        val coverHex = if (cover.isFile) rustOption(hex(cover.readBytes())) else "None"
        out.append(
            "    SearchFileCase { manga_url: ${rustString(name)}, " +
                "files: &[${files.joinToString(", ") { rustString(it) }}], cover_hex: $coverHex },\n",
        )
    }
}
out.append("];\n\n")

out.append("pub struct FormatCase {\n")
out.append("    pub chapter_url: &'static str,\n")
out.append("    pub format: Option<&'static str>,\n")
out.append("    pub error: Option<&'static str>,\n}\n\n")
out.append("pub const FORMAT_CASES: &[FormatCase] = &[\n")
run {
    val root = freshRoot("formats")
    val (source, _) = newSource(root)
    pageUrls.plus(listOf("Rar/Chapter 1.cbr", "ALPHA 1/note.txt")).distinct().forEach { chapterUrl ->
        val chapter = SChapterImpl()
        chapter.url = chapterUrl
        chapter.name = chapterUrl.substringAfterLast('/')
        val (format, error) = try {
            val value = source.getFormat(chapter)
            val label = when (value) {
                is eu.kanade.tachiyomi.source.local.io.Format.Directory -> "directory"
                is eu.kanade.tachiyomi.source.local.io.Format.Zip -> "zip"
                is eu.kanade.tachiyomi.source.local.io.Format.Rar -> "rar"
                is eu.kanade.tachiyomi.source.local.io.Format.Epub -> "epub"
            }
            label to null
        } catch (e: Throwable) {
            null to (e.message ?: e::class.simpleName)
        }
        out.append(
            "    FormatCase { chapter_url: ${rustString(chapterUrl)}, " +
                "format: ${rustOption(format)}, error: ${rustOption(error)} },\n",
        )
    }
}
out.append("];\n")

File(genDir, "cases.rs").writeText(out.toString())
workRoot.deleteRecursively()
println("wrote fixtures and ${searchCases.size} search cases; mangas=${mangaNames.size}")