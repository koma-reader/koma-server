import eu.kanade.tachiyomi.source.local.metadata.fillChapterMetadata
import eu.kanade.tachiyomi.source.local.metadata.fillMangaMetadata
import eu.kanade.tachiyomi.source.model.SChapterImpl
import eu.kanade.tachiyomi.source.model.SMangaImpl
import eu.kanade.tachiyomi.util.storage.EpubFile
import org.apache.commons.compress.archivers.zip.ZipArchiveEntry
import org.apache.commons.compress.archivers.zip.ZipArchiveOutputStream
import java.io.File
import java.text.SimpleDateFormat
import java.util.Locale

val fixtureRoot = File("tests/fixtures/storage")
val epubDir = File(fixtureRoot, "epub")
val genDir = File(fixtureRoot, "gen")
epubDir.mkdirs()
genDir.mkdirs()

fun writeZip(file: File, entries: LinkedHashMap<String, ByteArray>, separator: String) {
    ZipArchiveOutputStream(file).use { zip ->
        entries.forEach { (path, bytes) ->
            val entry = object : ZipArchiveEntry(path) {
                init {
                    setPlatform(ZipArchiveEntry.PLATFORM_UNIX)
                    setName(path.replace("/", separator))
                }
            }
            zip.putArchiveEntry(entry)
            zip.write(bytes)
            zip.closeArchiveEntry()
        }
    }
}

fun createEpub(
    name: String,
    packagePath: String = "OPS/book.opf",
    imageHrefs: List<String> = listOf("../images/page.jpg"),
    imagePaths: List<String> = listOf("OPS/images/page.jpg"),
    separator: String = "/",
    includeContainer: Boolean = true,
    containerXml: String? = null,
    packageXml: String? = null,
    pageXml: String? = null,
): File {
    val file = File(epubDir, name)
    val packageDirectory = packagePath.substringBeforeLast('/')
    val entries = linkedMapOf<String, ByteArray>()
    if (includeContainer) {
        entries["META-INF/container.xml"] =
            (containerXml ?: """
            <container>
                <rootfiles><rootfile full-path="${packagePath.replace("/", separator)}" /></rootfiles>
            </container>
            """.trimIndent()).toByteArray()
    }
    entries[packagePath] =
        (packageXml ?: """
        <package>
            <manifest>
                <item id="page" href="${"text/chapter.xhtml".replace("/", separator)}" media-type="application/xhtml+xml" />
            </manifest>
            <spine><itemref idref="page" /></spine>
        </package>
        """.trimIndent()).toByteArray()
    entries["$packageDirectory/text/chapter.xhtml"] =
        (pageXml ?: imageHrefs
            .joinToString("", prefix = "<html><body>", postfix = "</body></html>") {
                """<img src="${it.replace("/", separator)}" />"""
            }).toByteArray()
    imagePaths.forEach { entries[it] = byteArrayOf(1, 2, 3) }
    writeZip(file, entries, separator)
    return file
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

fun rustOption(value: String?): String = value?.let { "Some(${rustString(it)})" } ?: "None"

fun rustLong(value: Long): String {
    val negative = value < 0
    val digits = value.toString().removePrefix("-")
    val grouped = digits.reversed().chunked(3).joinToString("_").reversed()
    return if (negative) "-$grouped" else grouped
}

data class Case(
    val file: String,
    val href: String,
    val images: List<String>,
    val entries: List<Boolean>,
    val author: String?,
    val description: String?,
    val chapterName: String?,
    val scanlator: String?,
    val dateUpload: Long?,
)

val cases = mutableListOf<Case>()

fun record(name: String, file: File) {
    EpubFile(file).use { epub ->
        val href = epub.getPackageHref()
        val images = epub.getImagesFromPages()
        val entries = images.map { epub.getEntry(it) != null }
        val manga = SMangaImpl()
        manga.author = "INITIAL_AUTHOR"
        manga.description = "INITIAL_DESCRIPTION"
        epub.fillMangaMetadata(manga)
        val chapter = SChapterImpl()
        chapter.name = "INITIAL_NAME"
        chapter.scanlator = "INITIAL_SCANLATOR"
        chapter.date_upload = -99L
        epub.fillChapterMetadata(chapter)
        cases.add(
            Case(
                file = name,
                href = href,
                images = images,
                entries = entries,
                author = manga.author.takeUnless { it == "INITIAL_AUTHOR" },
                description = manga.description.takeUnless { it == "INITIAL_DESCRIPTION" },
                chapterName = chapter.name.takeUnless { it == "INITIAL_NAME" },
                scanlator = chapter.scanlator.takeUnless { it == "INITIAL_SCANLATOR" },
                dateUpload = chapter.date_upload.takeUnless { it == -99L },
            ),
        )
    }
}

record("basic.epub", createEpub("basic.epub"))

record(
    "dotsegments.epub",
    createEpub(
        "dotsegments.epub",
        imageHrefs = listOf("./../images/page.jpg", "/images/root.jpg", "../../outside.jpg"),
        imagePaths = listOf("OPS/images/page.jpg", "images/root.jpg", "outside.jpg"),
    ),
)

record("backslash.epub", createEpub("backslash.epub", separator = "\\"))

record(
    "fallback.epub",
    createEpub(
        "fallback.epub",
        packagePath = "OEBPS/content.opf",
        imagePaths = listOf("OEBPS/images/page.jpg"),
        includeContainer = false,
    ),
)

val metadataPackage = """
<package xmlns:dc="http://purl.org/dc/elements/1.1/" xmlns:opf="http://www.idpf.org/2007/opf" version="3.0">
  <metadata>
    <dc:title>  Títle   😀  Two  </dc:title>
    <dc:creator>Author   One</dc:creator>
    <dc:creator>Author Two</dc:creator>
    <dc:description>Desc <b>bold</b> tail</dc:description>
    <dc:publisher>Pub  Lisher</dc:publisher>
    <dc:date>2020-01-02T03:04:05+0000</dc:date>
    <meta property="dcterms:modified">2021-02-03T04:05:06+0130</meta>
  </metadata>
  <manifest>
    <item id="page" href="text/chapter.xhtml" media-type="application/xhtml+xml" />
  </manifest>
  <spine><itemref idref="page" /></spine>
</package>
""".trimIndent()
record(
    "metadata.epub",
    createEpub(
        "metadata.epub",
        packageXml = metadataPackage,
        imageHrefs = emptyList(),
        imagePaths = emptyList(),
    ),
)

val metaOnlyPackage = """
<package>
  <metadata>
    <meta property="dcterms:modified">2021-02-03T04:05:06+0130</meta>
  </metadata>
  <manifest>
    <item id="page" href="text/chapter.xhtml" media-type="application/xhtml+xml" />
  </manifest>
  <spine><itemref idref="page" /></spine>
</package>
""".trimIndent()
record(
    "meta_only.epub",
    createEpub(
        "meta_only.epub",
        packageXml = metaOnlyPackage,
        imageHrefs = emptyList(),
        imagePaths = emptyList(),
    ),
)

val quirksPackage = """
<Package>
  <Manifest>
    <Item ID="a" HREF="text/a.xhtml" MEDIA-TYPE="application/xhtml+xml" />
    <Item ID="b" HREF="text/b.xhtml" MEDIA-TYPE="text/html" />
    <Item ID="c" HREF="text/c.xhtml" MEDIA-TYPE="application/xhtml+xml" />
    <Item ID="a" HREF="text/dup.xhtml" MEDIA-TYPE="application/xhtml+xml" />
  </Manifest>
  <Spine>
    <ItemRef IDREF="a" />
    <ItemRef IDREF="b" />
    <ItemRef IDREF="missing" />
    <ItemRef IDREF="c" />
    <ItemRef IDREF="a" />
  </Spine>
</Package>
""".trimIndent()
record(
    "quirks.epub",
    createEpub(
        "quirks.epub",
        packageXml = quirksPackage,
        imageHrefs = emptyList(),
        imagePaths = listOf("OPS/text/one.jpg", "OPS/text/two.jpg", "OPS/three.jpg"),
    ).also { file ->
        writeZip(
            file,
            linkedMapOf(
                "META-INF/container.xml" to
                    """<container><rootfiles><rootfile full-path="OPS/book.opf" /></rootfiles></container>""".toByteArray(),
                "OPS/book.opf" to quirksPackage.toByteArray(),
                "OPS/text/a.xhtml" to
                    """<html><body><img SRC="one.jpg"/><image XLINK:HREF="two.jpg"/></body></html>""".toByteArray(),
                "OPS/text/b.xhtml" to
                    """<html><body><img src="../three.jpg"/></body></html>""".toByteArray(),
                "OPS/text/c.xhtml" to
                    """<html><body><svg><image xlink:href="../four.jpg"/></svg><img src="/five.jpg"/></body></html>""".toByteArray(),
                "OPS/text/dup.xhtml" to
                    """<html><body><img src="dup.jpg"/></body></html>""".toByteArray(),
                "OPS/text/one.jpg" to byteArrayOf(1, 2, 3),
                "OPS/text/two.jpg" to byteArrayOf(1, 2, 3),
                "OPS/three.jpg" to byteArrayOf(1, 2, 3),
            ),
            "/",
        )
    },
)

record(
    "two_pages.epub",
    createEpub(
        "two_pages.epub",
        packageXml = """
        <package>
          <manifest>
            <item id="p1" href="text/p1.xhtml" media-type="application/xhtml+xml"></item>
            <item id="p2" href="text/p2.xhtml" media-type="application/xhtml+xml"></item>
            <item id="p3" href="text/p3.xhtml" media-type="text/html"></item>
          </manifest>
          <spine>
            <itemref idref="p1"></itemref>
            <itemref idref="p2"></itemref>
            <itemref idref="p3"></itemref>
            <itemref idref="p1"></itemref>
          </spine>
        </package>
        """.trimIndent(),
        imageHrefs = emptyList(),
        imagePaths = listOf("OPS/text/a.jpg", "OPS/text/b.jpg", "OPS/b.jpg"),
    ).also { file ->
        writeZip(
            file,
            linkedMapOf(
                "META-INF/container.xml" to
                    """<container><rootfiles><rootfile full-path="OPS/book.opf" /></rootfiles></container>""".toByteArray(),
                "OPS/book.opf" to """
                <package>
                  <manifest>
                    <item id="p1" href="text/p1.xhtml" media-type="application/xhtml+xml"></item>
                    <item id="p2" href="text/p2.xhtml" media-type="application/xhtml+xml"></item>
                    <item id="p3" href="text/p3.xhtml" media-type="text/html"></item>
                  </manifest>
                  <spine>
                    <itemref idref="p1"></itemref>
                    <itemref idref="p2"></itemref>
                    <itemref idref="p3"></itemref>
                    <itemref idref="p1"></itemref>
                  </spine>
                </package>
                """.trimIndent().toByteArray(),
                "OPS/text/p1.xhtml" to
                    """<html><body><img src="a.jpg"/><image xlink:href="b.jpg"/></body></html>""".toByteArray(),
                "OPS/text/p2.xhtml" to
                    """<html><body><img src="../b.jpg"/></body></html>""".toByteArray(),
                "OPS/text/a.jpg" to byteArrayOf(1, 2, 3),
                "OPS/text/b.jpg" to byteArrayOf(1, 2, 3),
                "OPS/b.jpg" to byteArrayOf(1, 2, 3),
            ),
            "/",
        )
    },
)

record(
    "missing_package.epub",
    createEpub(
        "missing_package.epub",
        packagePath = "OPS/book.opf",
        containerXml = """<container><rootfiles><rootfile full-path="OPS/none.opf" /></rootfiles></container>""",
        imageHrefs = emptyList(),
        imagePaths = emptyList(),
    ),
)

record(
    "rootfile_without_path.epub",
    createEpub(
        "rootfile_without_path.epub",
        containerXml = """<container><rootfiles><rootfile /></rootfiles></container>""",
        imageHrefs = emptyList(),
        imagePaths = emptyList(),
    ),
)

val out = StringBuilder()
out.append("pub struct EpubCase {\n")
out.append("    pub file: &'static str,\n")
out.append("    pub href: &'static str,\n")
out.append("    pub images: &'static [&'static str],\n")
out.append("    pub entries: &'static [bool],\n")
out.append("    pub author: Option<&'static str>,\n")
out.append("    pub description: Option<&'static str>,\n")
out.append("    pub chapter_name: Option<&'static str>,\n")
out.append("    pub scanlator: Option<&'static str>,\n")
out.append("    pub date_upload: Option<i64>,\n")
out.append("}\n\n")
out.append("pub const EPUB_CASES: &[EpubCase] = &[\n")
for (case in cases) {
    out.append("    EpubCase {\n")
    out.append("        file: ${rustString(case.file)},\n")
    out.append("        href: ${rustString(case.href)},\n")
    out.append("        images: &[${case.images.joinToString(", ") { rustString(it) }}],\n")
    out.append("        entries: &[${case.entries.joinToString(", ")}],\n")
    out.append("        author: ${rustOption(case.author)},\n")
    out.append("        description: ${rustOption(case.description)},\n")
    out.append("        chapter_name: ${rustOption(case.chapterName)},\n")
    out.append("        scanlator: ${rustOption(case.scanlator)},\n")
    out.append("        date_upload: ${case.dateUpload?.let { "Some(${rustLong(it)})" } ?: "None"},\n")
    out.append("    },\n")
}
out.append("];\n\n")

val dateFormat = SimpleDateFormat("yyyy-MM-dd'T'HH:mm:ssZ", Locale.getDefault())
val dateInputs = listOf(
    "2020-01-02T03:04:05+0000",
    "2020-01-02T03:04:05+2359",
    "2020-01-02T03:04:05+2360",
    "2020-01-02T03:04:05+0060",
    "2020-01-02T03:04:05-2400",
    "2020-01-02T03:04:05+2500",
    "2020-01-02T03:04:05+1400",
    "2020-01-02T03:04:05+1260",
    "2020-01-02T03:04:05+999",
    "2020-01-02T03:04:05+000",
    "2020-01-02T03:04:05+00000",
    "2020-01-02T03:04:05+00:00",
    "2020-01-02T03:04:05Z",
    "2020-01-02T03:04:05z",
    "2020-01-02T03:04:05UTC",
    "2020-01-02T03:04:05utc",
    "2020-01-02T03:04:05GMT",
    "2020-01-02T03:04:05gmt",
    "2020-01-02T03:04:05GMT+05:30",
    "2020-01-02T03:04:05GMT-08:00",
    "2020-01-02T03:04:05GMT+0530",
    "2020-01-02T03:04:05GMT0",
    "2020-01-02T03:04:05+05",
    "2020-01-02T03:04:05 0530",
    "2020-01-02T03:04:05+0530 ",
    "+2020-01-02T03:04:05+0000",
    "2020-01-02T03:04:05+0000junk",
    "2020-01-02T03:04:05+0000extra2020",
    "2020-1-2T3:4:5+0000",
    "2020-01-02T03:04:5+0000",
    "2020-01-02T03:4:05+0000",
    "2020-01-02T03:04:05-0000",
    "2020-01-02t03:04:05+0000",
    "2020/01/02T03:04:05+0000",
    "2020-13-45T99:99:99+0000",
    "2020-02-30T00:00:00+0000",
    "2020-01-02T24:00:00+0000",
    "2020-01-02T25:61:61+0000",
    "2020-00-00T00:00:00+0000",
    " 2020-01-02T03:04:05+0000",
    "2020-01-02T03:04:05.123+0000",
    "garbage",
    "",
    "9999-12-31T23:59:59+0000",
    "1582-10-03T00:00:00+0000",
    "1582-10-04T00:00:00+0000",
    "1582-10-05T00:00:00+0000",
    "1582-10-10T00:00:00+0000",
    "1582-10-14T00:00:00+0000",
    "1582-10-15T00:00:00+0000",
    "1582-10-16T00:00:00+0000",
    "1500-01-01T00:00:00+0000",
    "1600-01-01T00:00:00+0000",
    "0001-01-01T00:00:00+0000",
    "0000-01-01T00:00:00+0000",
)
out.append("pub const DATE_CASES: &[(&str, Option<i64>)] = &[\n")
for (input in dateInputs) {
    val parsed = try {
        dateFormat.parse(input)?.time
    } catch (e: Throwable) {
        null
    }
    out.append("    (${rustString(input)}, ${parsed?.let { "Some(${rustLong(it)})" } ?: "None"}),\n")
}
out.append("];\n")

File(genDir, "epub_cases.rs").writeText(out.toString())
println("wrote ${cases.size} epub cases and ${dateInputs.size} date cases")
