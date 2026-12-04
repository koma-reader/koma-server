import suwayomi.tachidesk.opds.model.*
import suwayomi.tachidesk.opds.util.OpdsXmlUtil
import java.io.File

val out = File("rust/core/tests/fixtures/opds/xml")
out.mkdirs()

val cases = linkedMapOf(
    "gt" to "a>b",
    "dq" to "a\"b",
    "sq" to "a'b",
    "both-quotes" to "a\"b'c",
    "amp-lt-gt" to "a&b<c>d",
    "newline" to "a\nb",
    "tab" to "a\tb",
    "crlf" to "a\r\nb",
    "cdn-end" to "a]]>b",
    "spaces" to " ",
    "newline-only" to "\n",
    "unicode" to "é 你好 😀 \u00a0 \u200b",
    "leading-space" to "  padded  ",
)

for ((name, v) in cases) {
    val feed = OpdsFeedXml(
        id = "i",
        title = v,
        updated = "u",
        links = listOf(OpdsLinkXml(rel = "r", href = v, type = v, title = v)),
        entries = listOf(OpdsEntryXml(id = "e", title = v, updated = "u", content = OpdsContentXml(value = v), link = emptyList())),
    )
    val file = File(out, "escape-$name.xml")
    try {
        file.writeText(OpdsXmlUtil.serializeFeedToString(feed), Charsets.UTF_8)
        println("ok $name")
    } catch (e: Throwable) {
        file.writeText("ERROR ${e::class.java.name}: ${e.message}\n", Charsets.UTF_8)
        println("error $name ${e::class.java.name}: ${e.message}")
    }
}

val custom = OpdsFeedXml(
    xmlnsDublinCore = "urn:custom:dc",
    xmlnsThread = "urn:custom:thr",
    id = "i",
    title = "t",
    updated = "u",
    links = listOf(OpdsLinkXml(rel = "r", href = "h", thrCount = 1)),
    entries = listOf(OpdsEntryXml(id = "e", title = "t", updated = "u", link = emptyList(), issued = "x")),
)
File(out, "custom-xmlns-prefixed.xml").writeText(OpdsXmlUtil.serializeFeedToString(custom), Charsets.UTF_8)
println("ok custom-xmlns-prefixed")

val nulls = OpdsFeedXml(
    id = "i",
    title = "t",
    updated = "u",
    links = emptyList(),
    entries = listOf(OpdsEntryXml(id = "e", title = "t", updated = "u", link = emptyList())),
)
File(out, "feed-nulls.xml").writeText(OpdsXmlUtil.serializeFeedToString(nulls), Charsets.UTF_8)
println("ok feed-nulls")