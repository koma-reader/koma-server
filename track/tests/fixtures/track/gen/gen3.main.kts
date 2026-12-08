import kotlinx.serialization.json.Json
import suwayomi.tachidesk.manga.impl.track.tracker.anilist.dto.ALUserListMangaQueryResult
import suwayomi.tachidesk.manga.impl.track.tracker.kitsu.dto.KitsuAlgoliaSearchResult
import suwayomi.tachidesk.manga.impl.track.tracker.kitsu.dto.KitsuListSearchResult
import suwayomi.tachidesk.manga.impl.track.tracker.model.Track
import suwayomi.tachidesk.manga.impl.track.tracker.model.TrackImpl
import suwayomi.tachidesk.manga.impl.track.tracker.model.TrackSearch
import java.io.File
import java.util.TimeZone

val json = Json { ignoreUnknownKeys = true; explicitNulls = false }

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

fun canonTrack(t: Track): String = listOf(
    optInt(t.id), "I${t.manga_id}", "I${t.tracker_id}", "L${t.remote_id}", optLong(t.library_id),
    esc(t.title), dbl(t.last_chapter_read), "I${t.total_chapters}", dbl(t.score), "I${t.status}",
    "L${t.started_reading_date}", "L${t.finished_reading_date}", esc(t.tracking_url), "B${t.private}"
).joinToString("|")

val media = """{"id":1,"title":{"userPreferred":"Tit\u00e9 😀"},"coverImage":{"large":"http://c/1"},
"description":"A &amp; B<br>C","format":"MANGA","status":"RELEASING","startDate":{"year":2020,"month":5,"day":17},
"chapters":12,"averageScore":75,"staff":{"edges":[]}}"""

val userJson = """{"data":{"Page":{"mediaList":[
{"id":555,"status":"CURRENT","scoreRaw":85,"progress":3,"private":true,
"startedAt":{"year":2021,"month":2,"day":3},"completedAt":{"year":null,"month":null,"day":null},
"media":$media}
]}}}"""

val algoliaJson = """{"hits":[
{"id":9,"canonicalTitle":"K","chapterCount":3,"subtype":"manga","posterImage":{"original":"http://p"},
"synopsis":"s","averageRating":8.5,"startDate":1583020800,"endDate":null},
{"id":10,"canonicalTitle":"N","chapterCount":1,"subtype":"novel","posterImage":null,"synopsis":null,
"averageRating":null,"startDate":null,"endDate":null},
{"id":11,"canonicalTitle":"E","chapterCount":null,"subtype":null,"posterImage":null,"synopsis":null,
"averageRating":9.0,"startDate":null,"endDate":1600000000}
]}"""

val kitsuListJson = """{"data":[{"id":700,"attributes":{"status":"completed","startedAt":"2020-03-01T09:00:00.000Z",
"finishedAt":null,"ratingTwenty":17,"progress":9,"private":true}}],
"included":[{"id":88,"attributes":{"canonicalTitle":"KL","chapterCount":10,"mangaType":"manga",
"posterImage":{"original":"http://kp"},"synopsis":"ks","startDate":"2020-01-01","status":"current"}}]}"""

val malDetailsJson = """{"id":77,"title":"MAL 😀","synopsis":"S","num_chapters":5,"mean":7.25,
"main_picture":{"large":"http://m"},"status":"currently_publishing","media_type":"man","start_date":"2020-01-02"}"""

TimeZone.setDefault(TimeZone.getTimeZone("GMT+09:00"))
val offset = 32400

val sb = StringBuilder()
sb.append("pub const USER_LIST_CASES: &[(&str, i32, &[&str])] = &[\n")
sb.append("    (\"").append(esc(userJson)).append("\", ").append(offset).append(", &[\n")
val userTracks = json.decodeFromString<ALUserListMangaQueryResult>(userJson).data.page.mediaList.map { it.toALUserManga().toTrack() }
for (t in userTracks) sb.append("        \"").append(canonTrack(t)).append("\",\n")
sb.append("    ]),\n];\n\n")

sb.append("pub const KITSU_ALGOLIA_CASES: &[(&str, i32, &[&str])] = &[\n")
sb.append("    (\"").append(esc(algoliaJson)).append("\", ").append(offset).append(", &[\n")
val algolia = json.decodeFromString<KitsuAlgoliaSearchResult>(algoliaJson).hits.filter { it.subtype != "novel" }.map { it.toTrack() }
for (t in algolia) sb.append("        \"").append(canonSearch(t)).append("\",\n")
sb.append("    ]),\n];\n\n")

sb.append("pub const KITSU_LIST_CASES: &[(&str, i32, &[&str])] = &[\n")
sb.append("    (\"").append(esc(kitsuListJson)).append("\", ").append(offset).append(", &[\n")
val listTrack = json.decodeFromString<KitsuListSearchResult>(kitsuListJson).firstToTrack()
sb.append("        \"").append(canonTrack(listTrack)).append("\",\n")
sb.append("    ]),\n];\n\n")

val malTrack = TrackSearch.create(1).apply {
    remote_id = 77
    title = "MAL 😀"
    summary = "S"
    total_chapters = 5
    score = 7.25
    cover_url = "http://m"
    tracking_url = "https://myanimelist.net/manga/77"
    publishing_status = "currently publishing"
    publishing_type = "man"
    start_date = "2020-01-02"
}
sb.append("pub const MAL_DETAILS_CASES: &[(&str, i32, &[&str])] = &[\n")
sb.append("    (\"").append(esc(malDetailsJson)).append("\", ").append(offset).append(", &[\n")
sb.append("        \"").append(canonSearch(malTrack)).append("\",\n")
sb.append("    ]),\n];\n")

File("rust/track/tests/fixtures/track/gen/cases3.rs").writeText(sb.toString(), Charsets.UTF_8)
println("ok")