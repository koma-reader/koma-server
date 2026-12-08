import androidx.core.net.toUri
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonObject
import kotlinx.serialization.json.JsonNull
import okhttp3.FormBody
import suwayomi.tachidesk.manga.impl.track.Track
import suwayomi.tachidesk.manga.impl.track.tracker.anilist.Anilist
import suwayomi.tachidesk.manga.impl.track.tracker.anilist.AnilistApi
import suwayomi.tachidesk.manga.impl.track.tracker.anilist.toApiStatus
import suwayomi.tachidesk.manga.impl.track.tracker.kitsu.Kitsu
import suwayomi.tachidesk.manga.impl.track.tracker.kitsu.KitsuApi
import suwayomi.tachidesk.manga.impl.track.tracker.model.TrackImpl
import suwayomi.tachidesk.manga.impl.track.tracker.myanimelist.MyAnimeList
import suwayomi.tachidesk.manga.impl.track.tracker.myanimelist.MyAnimeListApi
import java.io.File
import java.text.SimpleDateFormat
import java.time.Instant
import java.time.ZoneId
import java.time.ZonedDateTime
import java.util.Date
import java.util.Locale
import java.util.TimeZone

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

fun optLong(v: Long?): String = if (v == null) "N" else "L$v"

fun formBody(vararg pairs: Pair<String, String>): String {
    val b = FormBody.Builder()
    for ((k, v) in pairs) b.add(k, v)
    val fb = b.build()
    val buf = okio.Buffer()
    fb.writeTo(buf)
    return buf.readUtf8()
}

fun queries(path: String): List<String> {
    val src = File(path).readText()
    val regex = Regex("val query =\\s*\\n\\s*\"\"\"([\\s\\S]*?)\"\"\"\\.trimMargin\\(\\)")
    return regex.findAll(src).map { m -> m.groupValues[1].replace("\${'\$'}", "$").trimMargin() }.toList()
}

fun createDate(dateValue: Long): String {
    if (dateValue == 0L) {
        return buildJsonObject { put("year", JsonNull); put("month", JsonNull); put("day", JsonNull) }.toString()
    }
    val dt = ZonedDateTime.ofInstant(Instant.ofEpochMilli(dateValue), ZoneId.systemDefault())
    return buildJsonObject { put("year", dt.year); put("month", dt.monthValue); put("day", dt.dayOfMonth) }.toString()
}

val sb = StringBuilder()

TimeZone.setDefault(TimeZone.getTimeZone("GMT+09:00"))
Locale.setDefault(Locale.US)
val offset = 32400
val dateFmt = SimpleDateFormat("yyyy-MM-dd", Locale.US)
val dtFmt = SimpleDateFormat("yyyy-MM-dd'T'HH:mm:ss.SSS'Z'", Locale.ENGLISH)
val mills = listOf(0L, 1L, -1L, 1583020800000L, 1583020799999L, -2208988800000L, 253402300799999L, 1234567890123L, 1583020800123L)
sb.append("pub const DATE_FORMAT_CASES: &[(i64, i32, &str)] = &[\n")
for (ms in mills) sb.append("    (").append(grp(ms)).append(", ").append(offset).append(", \"").append(esc(dateFmt.format(Date(ms)))).append("\"),\n")
sb.append("];\n\n")
sb.append("pub const KITSU_DATE_FORMAT_CASES: &[(i64, i32, &str)] = &[\n")
for (ms in mills) sb.append("    (").append(grp(ms)).append(", ").append(offset).append(", \"").append(esc(dtFmt.format(Date(ms)))).append("\"),\n")
sb.append("];\n\n")

val dateInputs = listOf("2020-01-01", "2020-1-5", "2020-13-40", "2020-00-00", "2020-02-30", "20201-1-1", "2020-123-1", "2020-01-999", "2020-01-01T00:00:00", "2020-01-0", "1970-01-01", "1969-12-31", "2020--1-1", " 2020-01-01", "")
sb.append("pub const DATE_PARSE_CASES: &[(i32, &str, Option<i64>)] = &[\n")
for (s in dateInputs) {
    val r = try { dateFmt.parse(s)?.time } catch (e: Throwable) { null }
    sb.append("    (").append(offset).append(", \"").append(esc(s)).append("\", ").append(if (r == null) "None" else "Some(" + grp(r) + ")").append("),\n")
}
sb.append("];\n\n")

val dtInputs = listOf("2020-01-01T00:00:00.000Z", "2020-01-01T25:70:99.9999Z", "2020-01-01T01:02:03.004Ztail", "2020-02-30T05:00:00.000Z", "2020-01-01T-1:00:00.000Z", "2020-01-01T00:00:00Z", "")
sb.append("pub const KITSU_DATE_PARSE_CASES: &[(i32, &str, Option<i64>)] = &[\n")
for (s in dtInputs) {
    val r = try { dtFmt.parse(s)?.time } catch (e: Throwable) { null }
    sb.append("    (").append(offset).append(", \"").append(esc(s)).append("\", ").append(if (r == null) "None" else "Some(" + grp(r) + ")").append("),\n")
}
sb.append("];\n\n")

val strict = listOf(Triple(2020, 1, 1), Triple(2020, 2, 30), Triple(2020, 13, 1), Triple(2020, 0, 5), Triple(0, 1, 1), Triple(-5, 3, 4), Triple(2019, 12, 31))
sb.append("pub const STRICT_DATE_CASES: &[StrictDateCase] = &[\n")
for ((y, m, d) in strict) {
    val v = try { java.time.LocalDate.of(y, m, d).atStartOfDay(ZoneId.systemDefault()).toInstant().toEpochMilli() } catch (e: Throwable) { null }
    sb.append("    (").append(offset).append(", Some(").append(y).append("), Some(").append(m).append("), Some(").append(d).append("), ").append(if (v == null) "None" else "Some(" + grp(v) + ")").append("),\n")
}
sb.append("    (").append(offset).append(", None, Some(1), Some(1), None),\n")
sb.append("];\n\n")

val htmlInputs = listOf("<i>Hello</i> <b>world</b>", "line1<br>line2<br/>line3<br />line4", "a &amp; b &quot;q&quot; &#39;s&#39; &lt;x&gt; &mdash; &#x1F600; &nbsp;", "  spaced   text  \n newline ", "<script>var x=1;</script>visible", "<!-- c -->after", "&unknown; &amp", "日本語 😀 <b>太字</b>", "x  <b>  y  </b>  z", "")
sb.append("pub const HTML_CASES: &[(&str, &str)] = &[\n")
for (s in htmlInputs) {
    val r = with(Track) { s.htmlDecode() }
    sb.append("    (\"").append(esc(s)).append("\", \"").append(esc(r)).append("\"),\n")
}
sb.append("];\n\n")

val anilistQueries = queries("server/src/main/kotlin/suwayomi/tachidesk/manga/impl/track/tracker/anilist/AnilistApi.kt")
val t = TrackImpl().apply {
    remote_id = 123456
    library_id = 987654
    last_chapter_read = 4.0
    total_chapters = 12
    status = Anilist.READING
    score = 7.5
    private = false
    started_reading_date = 1583020800000
    finished_reading_date = 0
}
val addBody = buildJsonObject {
    put("query", anilistQueries[0])
    putJsonObject("variables") {
        put("mangaId", t.remote_id)
        put("progress", t.last_chapter_read.toInt())
        put("status", with(t) { toApiStatus() })
        put("private", t.private)
    }
}.toString()
val updateBody = buildJsonObject {
    put("query", anilistQueries[1])
    putJsonObject("variables") {
        put("listId", t.library_id)
        put("progress", t.last_chapter_read.toInt())
        put("status", with(t) { toApiStatus() })
        put("score", t.score.toInt())
        put("startedAt", kotlinx.serialization.json.Json.parseToJsonElement(createDate(t.started_reading_date)))
        put("completedAt", kotlinx.serialization.json.Json.parseToJsonElement(createDate(t.finished_reading_date)))
        put("private", t.private)
    }
}.toString()
val deleteBody = buildJsonObject {
    put("query", anilistQueries[2])
    putJsonObject("variables") { put("listId", t.library_id) }
}.toString()
val searchBody = buildJsonObject {
    put("query", anilistQueries[3])
    putJsonObject("variables") { put("query", "Tit\u00e9 😀 \"q\" \\ \n") }
}.toString()
val findBody = buildJsonObject {
    put("query", anilistQueries[4])
    putJsonObject("variables") { put("id", 42); put("manga_id", t.remote_id) }
}.toString()
val userBody = buildJsonObject { put("query", anilistQueries[5]) }.toString()

sb.append("pub const ANILIST_REQUEST_CASES: &[&str] = &[\n")
for (b in listOf(addBody, updateBody, deleteBody, searchBody, findBody, userBody)) {
    sb.append("    \"").append(esc(b)).append("\",\n")
}
sb.append("];\n\n")
sb.append("pub const ANILIST_URLS: &[&str] = &[\n")
sb.append("    \"").append(esc(AnilistApi.authUrl().toString())).append("\",\n")
sb.append("    \"").append(esc(AnilistApi.mangaUrl(123456))).append("\",\n")
sb.append("];\n\n")

fun toMyAnimeListStatusOf(st: Int): String? = when (st) {
    MyAnimeList.READING -> "reading"
    MyAnimeList.COMPLETED -> "completed"
    MyAnimeList.ON_HOLD -> "on_hold"
    MyAnimeList.DROPPED -> "dropped"
    MyAnimeList.PLAN_TO_READ -> "plan_to_read"
    MyAnimeList.REREADING -> "reading"
    else -> null
}

sb.append("pub const MAL_URLS: &[&str] = &[\n")
val malSearch = "https://api.myanimelist.net/v2/manga".toUri().buildUpon()
    .appendQueryParameter("q", "a b&c=d/é😀".take(64)).appendQueryParameter("nsfw", "true").build().toString()
val malDetails = "https://api.myanimelist.net/v2/manga".toUri().buildUpon().appendPath("123456")
    .appendQueryParameter("fields", "id,title,synopsis,num_chapters,mean,main_picture,status,media_type,start_date").build().toString()
val malFind = "https://api.myanimelist.net/v2/manga".toUri().buildUpon().appendPath("123456")
    .appendQueryParameter("fields", "num_chapters,my_list_status{start_date,finish_date}").build().toString()
val malList = "https://api.myanimelist.net/v2/users/@me/mangalist".toUri().buildUpon()
    .appendQueryParameter("fields", "list_status{start_date,finish_date}").appendQueryParameter("limit", "250")
    .appendQueryParameter("offset", "250").build().toString()
for (u in listOf(MyAnimeListApi.mangaUrl(123456).toString(), malSearch, malDetails, malFind, malList)) {
    sb.append("    \"").append(esc(u)).append("\",\n")
}
sb.append("];\n\n")

val malUpdateBody = formBody(
    "status" to (toMyAnimeListStatusOf(t.status) ?: "reading"),
    "is_rereading" to (t.status == MyAnimeList.REREADING).toString(),
    "score" to t.score.toString(),
    "num_chapters_read" to t.last_chapter_read.toInt().toString(),
    "start_date" to dateFmt.format(Date(t.started_reading_date)),
    "finish_date" to ""
)
val malTokenBody = formBody(
    "client_id" to "3fda277931a4f9bc01fa4a715ce8b91d",
    "code" to "auth code/é",
    "code_verifier" to "verifier-_",
    "grant_type" to "authorization_code"
)
sb.append("pub const MAL_FORM_CASES: &[&str] = &[\n")
for (b in listOf(malUpdateBody, malTokenBody)) sb.append("    \"").append(esc(b)).append("\",\n")
sb.append("];\n\n")

fun kitsuDate(ms: Long): String? = if (ms == 0L) null else dtFmt.format(Date(ms))
fun kitsuScore(score: Double): String? = if (score > 0) (score * 2).toInt().toString() else null
val kitsuAdd = buildJsonObject {
    putJsonObject("data") {
        put("type", "libraryEntries")
        putJsonObject("attributes") {
            put("status", "current")
            put("progress", t.last_chapter_read.toInt())
            put("private", t.private)
        }
        putJsonObject("relationships") {
            putJsonObject("user") { putJsonObject("data") { put("id", "42"); put("type", "users") } }
            putJsonObject("media") { putJsonObject("data") { put("id", t.remote_id); put("type", "manga") } }
        }
    }
}.toString()
val kitsuUpdate = buildJsonObject {
    putJsonObject("data") {
        put("type", "libraryEntries")
        put("id", t.library_id)
        putJsonObject("attributes") {
            put("status", "current")
            put("progress", t.last_chapter_read.toInt())
            put("ratingTwenty", kitsuScore(t.score))
            put("startedAt", kitsuDate(t.started_reading_date))
            put("finishedAt", kitsuDate(t.finished_reading_date))
            put("private", t.private)
        }
    }
}.toString()
sb.append("pub const KITSU_BODY_CASES: &[&str] = &[\n")
for (b in listOf(kitsuAdd, kitsuUpdate)) sb.append("    \"").append(esc(b)).append("\",\n")
sb.append("];\n\n")
sb.append("pub const KITSU_URLS: &[&str] = &[\n")
val kFind = "https://kitsu.app/api/edge/library-entries".toUri().buildUpon()
    .encodedQuery("filter[manga_id]=123456&filter[user_id]=42").appendQueryParameter("include", "manga").build().toString()
val kGet = "https://kitsu.app/api/edge/library-entries".toUri().buildUpon()
    .encodedQuery("filter[id]=987654").appendQueryParameter("include", "manga").build().toString()
val kUser = "https://kitsu.app/api/edge/users".toUri().buildUpon().encodedQuery("filter[self]=true").build().toString()
for (u in listOf(KitsuApi.mangaUrl(123456), kFind, kGet, kUser)) sb.append("    \"").append(esc(u)).append("\",\n")
sb.append("];\n")
sb.append("pub const KITSU_FORM_CASES: &[&str] = &[\n")
val kLogin = formBody(
    "username" to "user name/é", "password" to "p@ss word", "grant_type" to "password",
    "client_id" to "dd031b32d2f56c990b1425efe6c42ad847e7fe3ab46bf1299f05ecd856bdb7dd",
    "client_secret" to "54d7307928f63414defd96399fc31ba847961ceaecef3a5fd93144e960c0e151"
)
sb.append("    \"").append(esc(kLogin)).append("\",\n")
sb.append("];\n")

File("rust/track/tests/fixtures/track/gen/cases2.rs").writeText(sb.toString(), Charsets.UTF_8)
println("ok")