import suwayomi.tachidesk.opds.constants.OpdsConstants
import suwayomi.tachidesk.opds.model.*
import suwayomi.tachidesk.opds.util.OpdsXmlUtil
import java.io.File

val out = File("rust/core/tests/fixtures/opds/xml")
out.mkdirs()

fun write(name: String, feed: OpdsFeedXml) {
    val file = File(out, "$name.xml")
    try {
        file.writeText(OpdsXmlUtil.serializeFeedToString(feed), Charsets.UTF_8)
        println("ok $name")
    } catch (e: Throwable) {
        file.writeText("ERROR ${e::class.java.name}: ${e.message}\n", Charsets.UTF_8)
        println("error $name ${e::class.java.name}")
    }
}

val author = OpdsAuthorXml(name = "Suwayomi", uri = "https://suwayomi.org/")

write(
    "feed-minimal",
    OpdsFeedXml(
        id = "urn:suwayomi:feed::en",
        title = "Suwayomi OPDS Catalog",
        updated = "2023-05-23T15:30:00Z",
        links = emptyList(),
        entries = emptyList(),
    ),
)

write(
    "feed-context",
    OpdsFeedXml(
        id = "urn:suwayomi:feed:library:series:en:page1:",
        title = "All Series",
        icon = "/api/v1/manga/1/thumbnail?opds=true",
        updated = "2024-01-02T03:04:05Z",
        author = author,
        links = listOf(
            OpdsLinkXml("self", "/api/opds/v1.2/library/series?pageNumber=1&lang=en", OpdsConstants.TYPE_ATOM_XML_FEED_ACQUISITION, "Current Feed"),
            OpdsLinkXml("start", "/api/opds/v1.2?lang=en", OpdsConstants.TYPE_ATOM_XML_FEED_NAVIGATION, "Catalog Root"),
        ),
        query = OpdsSearchQueryXml("searchTerms", "fixture & co"),
        totalResults = 3L,
        itemsPerPage = 2,
        startIndex = 1,
        entries = emptyList(),
    ),
)

write(
    "feed-entry-all-fields",
    OpdsFeedXml(
        id = "fid",
        title = "ftitle",
        updated = "2024-01-02T03:04:05Z",
        links = listOf(OpdsLinkXml("self", "/x", null, null)),
        entries = listOf(
            OpdsEntryXml(
                id = "eid",
                title = "etitle",
                updated = "2024-01-02T03:04:05Z",
                summary = OpdsSummaryXml("text", "the summary"),
                content = OpdsContentXml("text", "the content"),
                link = listOf(
                    OpdsLinkXml("alternate", "https://example.com/a?b=1&c=2", "text/html", "View on Web"),
                    OpdsLinkXml("subsection", "/api/opds/v1.2/series/1/chapters?lang=en", OpdsConstants.TYPE_ATOM_XML_FEED_ACQUISITION, "Fixture A"),
                ),
                authors = listOf(OpdsAuthorXml("Alice"), OpdsAuthorXml("Bob", "https://b.example/", "bob@example.com")),
                contributors = listOf(OpdsAuthorXml("Carol", null, "carol@example.com")),
                categories = listOf(
                    OpdsCategoryXml("http://opds-spec.org/category/genre", "Action", "Action & Adventure"),
                    OpdsCategoryXml(null, "Drama", "Drama"),
                ),
                extent = "150 pages",
                format = "application/pdf",
                language = "en",
                publisher = "Random House",
                issued = "2023-05-23",
                identifier = "urn:isbn:0-486-27557-4",
            ),
        ),
    ),
)

write(
    "feed-entry-summary-only",
    OpdsFeedXml(
        id = "i",
        title = "t",
        updated = "u",
        links = emptyList(),
        entries = listOf(
            OpdsEntryXml(
                id = "e",
                title = "t",
                updated = "u",
                summary = OpdsSummaryXml(value = "only summary"),
                link = emptyList(),
            ),
        ),
    ),
)

write(
    "feed-entry-content-defaults",
    OpdsFeedXml(
        id = "i",
        title = "t",
        updated = "u",
        links = emptyList(),
        entries = listOf(
            OpdsEntryXml(
                id = "e",
                title = "t",
                updated = "u",
                content = OpdsContentXml(),
                summary = OpdsSummaryXml(),
                link = emptyList(),
            ),
        ),
    ),
)

write(
    "feed-empty-strings",
    OpdsFeedXml(
        id = "",
        title = "",
        icon = "",
        updated = "",
        author = OpdsAuthorXml("", "", ""),
        links = listOf(OpdsLinkXml("", "", "", "", "", false, 0, 0L, 0, 0, "", null)),
        query = OpdsSearchQueryXml("", ""),
        totalResults = 0L,
        itemsPerPage = 0,
        startIndex = 0,
        entries = listOf(
            OpdsEntryXml(
                id = "",
                title = "",
                updated = "",
                summary = OpdsSummaryXml("", ""),
                content = OpdsContentXml("", ""),
                link = listOf(OpdsLinkXml("", "")),
                authors = emptyList(),
                contributors = emptyList(),
                categories = emptyList(),
                extent = "",
                format = "",
                language = "",
                publisher = "",
                issued = "",
                identifier = "",
            ),
        ),
    ),
)

write(
    "feed-numbers",
    OpdsFeedXml(
        id = "i",
        title = "t",
        updated = "u",
        links = listOf(
            OpdsLinkXml(
                rel = "http://vaemendis.net/opds-pse/stream",
                href = "/x",
                thrCount = Int.MIN_VALUE,
                length = Long.MIN_VALUE,
                pseCount = Int.MAX_VALUE,
                pseLastRead = Int.MIN_VALUE,
            ),
            OpdsLinkXml(rel = "r", href = "h", thrCount = 0, length = Long.MAX_VALUE, pseCount = 0),
        ),
        totalResults = Long.MAX_VALUE,
        itemsPerPage = Int.MAX_VALUE,
        startIndex = Int.MIN_VALUE,
        entries = emptyList(),
    ),
)

write(
    "feed-custom-xmlns",
    OpdsFeedXml(
        xmlns = "urn:custom:atom",
        xmlnsXsd = "urn:custom:xsd",
        xmlnsXsi = "urn:x",
        xmlnsOpds = "urn:y",
        xmlnsDublinCore = "urn:z",
        xmlnsPse = "urn:p",
        xmlnsOpenSearch = "urn:o",
        xmlnsThread = "urn:t",
        id = "i",
        title = "t",
        updated = "u",
        links = emptyList(),
        entries = emptyList(),
    ),
)

write(
    "feed-indirect-acquisition",
    OpdsFeedXml(
        id = "i",
        title = "t",
        updated = "u",
        links = listOf(
            OpdsLinkXml(
                rel = OpdsConstants.LINK_REL_ACQUISITION_OPEN_ACCESS,
                href = "/download/1",
                type = "application/atom+xml;type=entry;profile=opds-catalog",
                title = "Download",
                indirectAcquisition = listOf(
                    OpdsIndirectAcquisitionXml(
                        "application/vnd.readium.lcp.license.v1.0+json",
                        listOf(
                            OpdsIndirectAcquisitionXml("application/epub+zip"),
                            OpdsIndirectAcquisitionXml("application/pdf", null),
                        ),
                    ),
                    OpdsIndirectAcquisitionXml("application/epub+zip", emptyList()),
                ),
            ),
        ),
        entries = emptyList(),
    ),
)

write(
    "feed-link-attribute-combos",
    OpdsFeedXml(
        id = "i",
        title = "t",
        updated = "u",
        links = listOf(
            OpdsLinkXml(rel = "r1", href = "h1", facetGroup = "Group", activeFacet = true),
            OpdsLinkXml(rel = "r2", href = "h2", facetGroup = "Group", activeFacet = false),
            OpdsLinkXml(rel = "r3", href = "h3", activeFacet = true, thrCount = 7),
            OpdsLinkXml(rel = "r4", href = "h4", length = 1234567890123L),
            OpdsLinkXml(rel = "r5", href = "h5", pseCount = 12, pseLastRead = 3, pseLastReadDate = "2024-01-02T03:04:05Z"),
            OpdsLinkXml(rel = "r6", href = "h6", facetGroup = "G", thrCount = 1, pseCount = 2),
            OpdsLinkXml(rel = "r7", href = "h7", indirectAcquisition = emptyList()),
        ),
        entries = emptyList(),
    ),
)

val twoEntries = listOf(
    OpdsEntryXml(
        id = "a",
        title = "A",
        updated = "u",
        content = OpdsContentXml(value = "first"),
        link = listOf(OpdsLinkXml("subsection", "/a")),
        authors = listOf(OpdsAuthorXml("X"), OpdsAuthorXml("Y")),
    ),
    OpdsEntryXml(
        id = "b",
        title = "B",
        updated = "u",
        link = listOf(OpdsLinkXml("subsection", "/b"), OpdsLinkXml("image", "/b.png", "image/png")),
        contributors = listOf(OpdsAuthorXml("Z", "u", null)),
    ),
)

write(
    "feed-multiple-entries",
    OpdsFeedXml(id = "i", title = "t", updated = "u", links = emptyList(), entries = twoEntries),
)