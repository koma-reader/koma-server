import kotlinx.serialization.json.Json
import suwayomi.tachidesk.manga.impl.track.tracker.anilist.dto.ALSearchResult
import suwayomi.tachidesk.manga.impl.track.tracker.anilist.dto.ALOAuth
import suwayomi.tachidesk.manga.impl.track.tracker.anilist.toApiScore
import suwayomi.tachidesk.manga.impl.track.tracker.extractToken
import suwayomi.tachidesk.manga.impl.track.tracker.model.Track
import suwayomi.tachidesk.manga.impl.track.tracker.model.TrackImpl
import suwayomi.tachidesk.manga.impl.track.tracker.model.TrackSearch
import java.io.File

val json = Json { ignoreUnknownKeys = true; explicitNulls = false }

fun grp(v: Long): String {
    val negative = v < 0
    val digits = kotlin.math.abs(v).toString()
    val sb = StringBuilder()
    for ((i, c) in digits.withIndex()) {
        if (i > 0 && (digits.length - i) % 3 == 0) sb.append('_')
        sb.append(c)
    }
    return (if (negative) "-" else "") + sb
}

fun esc(s: String): String {
    val sb = StringBuilder()
    var i = 0
    while (i < s.length) {
        val cp = s.codePointAt(i)
        when {
            cp == 0x5c -> sb.append("\\\\")
            cp == 0x22 -> sb.append("\\\"")
            cp == 0x0a -> sb.append("\\n")
            cp == 0x0d -> sb.append("\\r")
            cp == 0x09 -> sb.append("\\t")
            cp in 32..126 -> sb.append(cp.toChar())
            else -> sb.append("\\u{").append(cp.toString(16)).append("}")
        }
        i += Character.charCount(cp)
    }
    return sb.toString()
}

fun optInt(v: Int?): String = if (v == null) "N" else "I$v"
fun optLong(v: Long?): String = if (v == null) "N" else "L$v"
fun dbl(v: Double): String = "D" + java.lang.Double.doubleToLongBits(v).toULong().toString(16)

fun canonSearch(t: TrackSearch): String = listOf(
    optInt(t.id), "I${t.manga_id}", "I${t.tracker_id}", "L${t.remote_id}", optLong(t.library_id),
    esc(t.title), dbl(t.last_chapter_read), "I${t.total_chapters}", dbl(t.score), "I${t.status}",
    "L${t.started_reading_date}", "L${t.finished_reading_date}", esc(t.tracking_url),
    "B${t.private}", esc(t.authors.joinToString("\u0002")), esc(t.artists.joinToString("\u0002")),
    esc(t.cover_url), esc(t.summary), esc(t.publishing_status), esc(t.publishing_type), esc(t.start_date)
).joinToString("|")

val tokens = listOf(
    Triple("http://x/?access_token=abc&state=1", "access_token", "abc"),
    Triple("http://x/?nope&code=12 3", "code", "12 3"),
    Triple("a=1&access_token=日😀", "access_token", "日😀"),
    Triple("access_token=", "access_token", ""),
    Triple("access_token=a=b", "access_token", "a=b"),
    Triple("foo", "access_token", null),
    Triple("xaccess_token=q", "access_token", "q"),
    Triple("access_token=a\nb", "access_token", null),
    Triple("access_token=a\n", "access_token", "a")
)

val searchJson = """
{"data":{"Page":{"media":[
{"id":1,"title":{"userPreferred":"Tit\u00e9 😀"},"coverImage":{"large":"http://c/1"},
"description":"A &amp; B<br>C &lt;x&gt;","format":"ONE_SHOT","status":"FINISHED",
"startDate":{"year":2020,"month":5,"day":17},"chapters":12,"averageScore":75,
"staff":{"edges":[
{"role":"Story & Art","id":7,"node":{"name":{"full":"Full","userPreferred":"Pref","native":"Nat"}}},
{"role":"Art","id":8,"node":{"name":{"full":null,"userPreferred":null,"native":"Native"}}},
{"role":"Assistant","id":9,"node":{"name":{"full":"A","userPreferred":"B","native":"C"}}}
]}},
{"id":2,"title":{"userPreferred":""},"coverImage":{"large":""},
"description":null,"format":"MANGA","status":null,"startDate":{"year":null,"month":null,"day":null},
"chapters":null,"averageScore":null,"staff":{"edges":[]}}
]}}}
""".trimIndent()

val offset = 32400
val results = json.decodeFromString<ALSearchResult>(searchJson).data.page.media.map { it.toALManga() }

val scoreTypes = listOf("POINT_10", "POINT_100", "POINT_5", "POINT_3", "POINT_10_DECIMAL", "NOPE")
val scoreValues = listOf(0.0, 1.0, 24.0, 30.0, 49.99, 70.0, 90.0, 100.0)

val oauth = ALOAuth("tok", "Bearer", 123, 456)

val sb = StringBuilder()
sb.append("pub const TOKEN_CASES: &[(&str, &str, Option<&str>)] = &[\n")
for ((input, key, _) in tokens) {
    val actual = input.extractToken(key)
    sb.append("    (\"").append(esc(input)).append("\", \"").append(key).append("\", ")
    sb.append(if (actual == null) "None" else "Some(\"" + esc(actual) + "\")").append("),\n")
}
sb.append("];\n\n")

sb.append("pub const SEARCH_CASES: &[(&str, i32, &[&str])] = &[\n")
sb.append("    (\"").append(esc(searchJson)).append("\", ").append(offset).append(", &[\n")
for (m in results) sb.append("        \"").append(canonSearch(m.toTrack())).append("\",\n")
sb.append("    ]),\n];\n\n")

sb.append("pub const SCORE_CASES: &[(&str, u64, &str)] = &[\n")
for (s in scoreValues) for (t in scoreTypes) {
    val tr = TrackImpl().apply { score = s }
    val r = try { tr.toApiScore(t) } catch (e: Throwable) { "ERR" }
    sb.append("    (\"").append(t).append("\", ").append(grp(java.lang.Double.doubleToLongBits(s).toULong().toLong())).append("u64, \"").append(esc(r)).append("\"),\n")
}
sb.append("];\n\n")

sb.append("pub const OAUTH_JSON: &str = \"").append(esc(json.encodeToString(oauth))).append("\";\n")
sb.append("pub const OAUTH_NULL_JSON: &str = \"").append(esc(json.encodeToString<ALOAuth?>(null))).append("\";\n")

File("rust/track/tests/fixtures/track/gen/cases.rs").writeText(sb.toString(), Charsets.UTF_8)
println("ok " + results.size)