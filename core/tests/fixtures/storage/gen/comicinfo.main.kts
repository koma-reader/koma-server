import eu.kanade.tachiyomi.source.local.metadata.ComicInfo
import eu.kanade.tachiyomi.source.local.metadata.ComicInfoPublishingStatus
import eu.kanade.tachiyomi.source.local.metadata.copyFromComicInfo
import eu.kanade.tachiyomi.source.model.SMangaImpl
import nl.adaptivity.xmlutil.core.KtXmlReader
import nl.adaptivity.xmlutil.serialization.XML
import java.io.File

val fixtureRoot = File("tests/fixtures/storage")
val comicDir = File(fixtureRoot, "comicinfo")
val genDir = File(fixtureRoot, "gen")
comicDir.mkdirs()
genDir.mkdirs()

val xml = XML.v1 {
    policy {
        ignoreUnknownChildren()
        autoPolymorphic = true
    }
    setIndent(2)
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

fun rustInt(value: Int): String {
    val negative = value < 0
    val digits = value.toString().removePrefix("-")
    val grouped = digits.reversed().chunked(3).joinToString("_").reversed()
    return if (negative) "-$grouped" else grouped
}

fun rustLong(value: Long): String {
    val negative = value < 0
    val digits = value.toString().removePrefix("-")
    val grouped = digits.reversed().chunked(3).joinToString("_").reversed()
    return if (negative) "-$grouped" else grouped
}

val fixtures = linkedMapOf(
    "full.xml" to """
    <ComicInfo>
      <Title>Títle 🎯</Title>
      <Series>Séries 😀</Series>
      <Number>0042</Number>
      <Summary>Résumé  ♥
line2</Summary>
      <Writer>Writer A, Writer B</Writer>
      <Penciller>Pen A,Pen B</Penciller>
      <Inker>Ink A</Inker>
      <Colorist>Col A</Colorist>
      <Letterer>Let A</Letterer>
      <CoverArtist>Cover A</CoverArtist>
      <Translator>Trans A</Translator>
      <Genre> Action ,  Drama </Genre>
      <Tags> Tag1 , Tag2 </Tags>
      <Web>https://example.com/漫画</Web>
      <Day>31</Day>
      <Month>12</Month>
      <Year>2026</Year>
    </ComicInfo>
    """.trimIndent(),
    "ty_namespace.xml" to """
    <ComicInfo xmlns:ty="http://www.w3.org/2001/XMLSchema">
      <Series>Series</Series>
      <ty:PublishingStatusTachiyomi>Completed</ty:PublishingStatusTachiyomi>
      <ty:Categories>Cat1, Cat2</ty:Categories>
    </ComicInfo>
    """.trimIndent(),
    "ty_default_namespace.xml" to """
    <ComicInfo xmlns:ty="http://www.w3.org/2001/XMLSchema">
      <PublishingStatusTachiyomi xmlns="http://www.w3.org/2001/XMLSchema">Licensed</PublishingStatusTachiyomi>
    </ComicInfo>
    """.trimIndent(),
    "ty_other_prefix.xml" to """
    <ComicInfo xmlns:zz="http://www.w3.org/2001/XMLSchema">
      <zz:PublishingStatusTachiyomi>On hiatus</zz:PublishingStatusTachiyomi>
    </ComicInfo>
    """.trimIndent(),
    "ty_wrong_namespace.xml" to """
    <ComicInfo xmlns:ty="http://example.com">
      <ty:PublishingStatusTachiyomi>Completed</ty:PublishingStatusTachiyomi>
    </ComicInfo>
    """.trimIndent(),
    "status_spaces.xml" to """
    <ComicInfo xmlns:ty="http://www.w3.org/2001/XMLSchema">
      <ty:PublishingStatusTachiyomi> On hiatus </ty:PublishingStatusTachiyomi>
    </ComicInfo>
    """.trimIndent(),
    "sparse.xml" to """
    <ComicInfo>
      <Series>S</Series>
    </ComicInfo>
    """.trimIndent(),
    "empty.xml" to """<ComicInfo></ComicInfo>""",
    "self_closing.xml" to """<ComicInfo />""",
    "unknown_children.xml" to """
    <ComicInfo>
      <Series>S</Series>
      <UnknownThing>x</UnknownThing>
      <Manga>Manga</Manga>
    </ComicInfo>
    """.trimIndent(),
    "numbers.xml" to """
    <ComicInfo>
      <Day>-3</Day>
      <Month>0</Month>
      <Year>2147483647</Year>
    </ComicInfo>
    """.trimIndent(),
    "numbers_plus_whitespace.xml" to """
    <ComicInfo>
      <Day>+5</Day>
      <Month> 6</Month>
      <Year>0007</Year>
    </ComicInfo>
    """.trimIndent(),
    "artist_edges.xml" to """
    <ComicInfo>
      <Penciller>Pen A, Pen B, </Penciller>
      <Inker>,Start</Inker>
      <Colorist>, ,</Colorist>
    </ComicInfo>
    """.trimIndent(),
    "genre_dupes.xml" to """
    <ComicInfo>
      <Genre> a</Genre>
      <Tags>a </Tags>
      <Categories> a</Categories>
    </ComicInfo>
    """.trimIndent(),
    "empty_values.xml" to """
    <ComicInfo>
      <Series></Series>
      <Writer></Writer>
      <Genre></Genre>
      <Penciller></Penciller>
    </ComicInfo>
    """.trimIndent(),
    "whitespace.xml" to """
    <ComicInfo>
      <Series>   </Series>
      <Writer>   </Writer>
      <Genre>  ,  </Genre>
      <Tags> a,,b </Tags>
      <Categories></Categories>
      <Penciller></Penciller>
    </ComicInfo>
    """.trimIndent(),
    "overflow.xml" to """
    <ComicInfo>
      <Year>2147483648</Year>
    </ComicInfo>
    """.trimIndent(),
    "hex.xml" to """
    <ComicInfo>
      <Day>0x10</Day>
    </ComicInfo>
    """.trimIndent(),
    "duplicate.xml" to """
    <ComicInfo>
      <Series>first</Series>
      <Series>second</Series>
    </ComicInfo>
    """.trimIndent(),
    "nested_child.xml" to """<ComicInfo><Series>a<b>x</b>c</Series></ComicInfo>""",
    "cdata.xml" to """<ComicInfo><Series><![CDATA[a<b>c]]></Series></ComicInfo>""",
    "entity.xml" to """<ComicInfo><Series>a&amp;b&#233;</Series></ComicInfo>""",
    "malformed.xml" to """<ComicInfo><Series>S</ComicInfo>""",
    "wrong_root.xml" to """<comicinfo><Series>S</Series></comicinfo>""",
    "root_namespace.xml" to """<ComicInfo xmlns="http://example.com"><Series>S</Series></ComicInfo>""",
)

val results = mutableListOf<String>()
val out = StringBuilder()
out.append("pub struct ComicInfoCase {\n")
out.append("    pub file: &'static str,\n")
out.append("    pub is_error: bool,\n")
for (field in listOf(
    "title", "series", "number", "summary", "writer", "penciller", "inker", "colorist",
    "letterer", "cover_artist", "translator", "genre", "tags", "web", "publishing_status",
    "categories",
)) {
    out.append("    pub ${field}: Option<&'static str>,\n")
}
for (field in listOf("day", "month", "year")) {
    out.append("    pub ${field}: Option<i32>,\n")
}
out.append("    pub manga_title: Option<&'static str>,\n")
out.append("    pub manga_author: Option<&'static str>,\n")
out.append("    pub manga_artist: Option<&'static str>,\n")
out.append("    pub manga_description: Option<&'static str>,\n")
out.append("    pub manga_genre: Option<&'static str>,\n")
out.append("    pub manga_status: i32,\n")
out.append("}\n\n")
out.append("pub const COMIC_INFO_CASES: &[ComicInfoCase] = &[\n")

for ((name, text) in fixtures) {
    File(comicDir, name).writeText(text, Charsets.UTF_8)
    out.append("    ComicInfoCase {\n")
    out.append("        file: ${rustString(name)},\n")
    try {
        val comicInfo = KtXmlReader(text.byteInputStream(Charsets.UTF_8), "UTF-8").use {
            xml.decodeFromReader<ComicInfo>(it)
        }
        val manga = SMangaImpl()
        manga.title = "initial-title"
        manga.author = "initial-author"
        manga.artist = "initial-artist"
        manga.description = "initial-description"
        manga.genre = "initial-genre"
        manga.status = -7
        manga.copyFromComicInfo(comicInfo)
        out.append("        is_error: false,\n")
        out.append("        title: ${rustOption(comicInfo.title?.value)},\n")
        out.append("        series: ${rustOption(comicInfo.series?.value)},\n")
        out.append("        number: ${rustOption(comicInfo.number?.value)},\n")
        out.append("        summary: ${rustOption(comicInfo.summary?.value)},\n")
        out.append("        writer: ${rustOption(comicInfo.writer?.value)},\n")
        out.append("        penciller: ${rustOption(comicInfo.penciller?.value)},\n")
        out.append("        inker: ${rustOption(comicInfo.inker?.value)},\n")
        out.append("        colorist: ${rustOption(comicInfo.colorist?.value)},\n")
        out.append("        letterer: ${rustOption(comicInfo.letterer?.value)},\n")
        out.append("        cover_artist: ${rustOption(comicInfo.coverArtist?.value)},\n")
        out.append("        translator: ${rustOption(comicInfo.translator?.value)},\n")
        out.append("        genre: ${rustOption(comicInfo.genre?.value)},\n")
        out.append("        tags: ${rustOption(comicInfo.tags?.value)},\n")
        out.append("        web: ${rustOption(comicInfo.web?.value)},\n")
        out.append("        publishing_status: ${rustOption(comicInfo.publishingStatus?.value)},\n")
        out.append("        categories: ${rustOption(comicInfo.categories?.value)},\n")
        out.append("        day: ${comicInfo.day?.value?.let { "Some(${rustInt(it)})" } ?: "None"},\n")
        out.append("        month: ${comicInfo.month?.value?.let { "Some(${rustInt(it)})" } ?: "None"},\n")
        out.append("        year: ${comicInfo.year?.value?.let { "Some(${rustInt(it)})" } ?: "None"},\n")
        out.append("        manga_title: ${rustOption(manga.title)},\n")
        out.append("        manga_author: ${rustOption(manga.author)},\n")
        out.append("        manga_artist: ${rustOption(manga.artist)},\n")
        out.append("        manga_description: ${rustOption(manga.description)},\n")
        out.append("        manga_genre: ${rustOption(manga.genre)},\n")
        out.append("        manga_status: ${rustInt(manga.status)},\n")
        results.add("$name OK status=${manga.status} genre=${manga.genre}")
    } catch (e: Throwable) {
        out.append("        is_error: true,\n")
        for (field in listOf(
            "title", "series", "number", "summary", "writer", "penciller", "inker", "colorist",
            "letterer", "cover_artist", "translator", "genre", "tags", "web", "publishing_status",
            "categories", "manga_title", "manga_author", "manga_artist", "manga_description",
            "manga_genre",
        )) {
            out.append("        ${field}: None,\n")
        }
        out.append("        day: None,\n        month: None,\n        year: None,\n")
        out.append("        manga_status: 0,\n")
        results.add("$name ERROR ${e::class.simpleName}")
    }
    out.append("    },\n")
}
out.append("];\n\n")

out.append("pub const STATUS_FROM_COMIC_INFO: &[(&str, i32)] = &[\n")
for (value in listOf(
    "Ongoing",
    "Completed",
    "Licensed",
    "Publishing finished",
    "Cancelled",
    "On hiatus",
    "Unknown",
    "ongoing",
    " On hiatus ",
    "",
)) {
    out.append("    (${rustString(value)}, ${rustInt(ComicInfoPublishingStatus.toSMangaValue(value))}),\n")
}
out.append("];\n\n")

out.append("pub const STATUS_FROM_SMANGA: &[(i64, &str)] = &[\n")
for (value in listOf(-1L, 0L, 1L, 2L, 3L, 4L, 5L, 6L, 7L, 2147483648L, 4294967297L)) {
    out.append("    (${rustLong(value)}, ${rustString(ComicInfoPublishingStatus.toComicInfoValue(value))}),\n")
}
out.append("];\n")

File(genDir, "comic_info_cases.rs").writeText(out.toString())
results.forEach { println(it) }
