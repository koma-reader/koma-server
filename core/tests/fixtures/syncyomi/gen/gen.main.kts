
import kotlinx.serialization.Serializable
import kotlinx.serialization.builtins.serializer
import kotlinx.serialization.json.Json
import kotlinx.serialization.protobuf.ProtoBuf
import kotlinx.serialization.SerializationException
import okhttp3.Headers
import okhttp3.Protocol
import okhttp3.Request
import okhttp3.RequestBody
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.Response
import okhttp3.ResponseBody.Companion.toResponseBody
import okhttp3.MediaType.Companion.toMediaType
import okio.Buffer
import suwayomi.tachidesk.manga.impl.backup.proto.models.Backup
import suwayomi.tachidesk.manga.impl.backup.proto.models.BackupCategory
import suwayomi.tachidesk.manga.impl.backup.proto.models.BackupChapter
import suwayomi.tachidesk.manga.impl.backup.proto.models.BackupHistory
import suwayomi.tachidesk.manga.impl.backup.proto.models.BackupManga
import suwayomi.tachidesk.manga.impl.backup.proto.models.BackupSource
import java.io.File
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.seconds

val rows = mutableListOf<String>()

fun hex(b: ByteArray): String = b.joinToString("") { "%02x".format(it) }

fun enc(x: Any): String =
    when (x) {
        is ByteArray -> hex(x)
        is String -> hex(x.toByteArray(Charsets.UTF_8))
        else -> error("bad field")
    }

fun row(kind: String, vararg fields: Any) {
    rows.add((listOf(kind) + fields.map { enc(it) }).joinToString("\t"))
}

fun pb(b: Backup): ByteArray = ProtoBuf.encodeToByteArray(Backup.serializer(), b)

fun unpb(b: ByteArray): Backup = ProtoBuf.decodeFromByteArray(Backup.serializer(), b)

fun m(
    url: String,
    title: String = url,
    source: Long = 1L,
    version: Long = 0L,
    lastModifiedAt: Long = 0L,
    favorite: Boolean = true,
    categories: List<Int> = emptyList(),
    chapters: List<BackupChapter> = emptyList(),
) = BackupManga(source = source, url = url, title = title, version = version, lastModifiedAt = lastModifiedAt, favorite = favorite, categories = categories, chapters = chapters)

fun c(
    url: String,
    name: String = url,
    sourceOrder: Int = 0,
    version: Long = 0L,
    lastModifiedAt: Long = 0L,
) = BackupChapter(url = url, name = name, sourceOrder = sourceOrder, version = version, lastModifiedAt = lastModifiedAt)

fun cat(
    name: String,
    order: Int,
    uid: Long = 0L,
    version: Long = 0L,
    lastModifiedAt: Long = 0L,
) = BackupCategory(name = name, order = order, uid = uid, version = version, lastModifiedAt = lastModifiedAt)

fun src(name: String, id: Long) = BackupSource(name = name, sourceId = id)

fun mergeSyncDataV(local: Backup?, remote: Backup?, lastSyncMs: Long, syncingChapters: Boolean): Backup {
    val mergedCategoriesList = mergeCategoriesLists(lastSyncMs, local?.backupCategories, remote?.backupCategories)
    val mergedMangaList =
        mergeMangaLists(
            lastSyncMs,
            syncingChapters,
            local?.backupManga,
            remote?.backupManga,
            local?.backupCategories ?: emptyList(),
            remote?.backupCategories ?: emptyList(),
            mergedCategoriesList,
        )
    val mergedSourcesList = mergeSourcesLists(local?.backupSources, remote?.backupSources)
    return Backup(
        backupManga = mergedMangaList,
        backupCategories = mergedCategoriesList,
        backupSources = mergedSourcesList,
        meta = emptyMap(),
        serverSettings = null,
        userSettings = null,
    )
}

fun mergeMangaLists(
    lastSyncMs: Long,
    syncingChapters: Boolean,
    localMangaList: List<BackupManga>?,
    remoteMangaList: List<BackupManga>?,
    localCategories: List<BackupCategory>,
    remoteCategories: List<BackupCategory>,
    mergedCategories: List<BackupCategory>,
): List<BackupManga> {
    val localMangaListSafe = localMangaList.orEmpty()
    val remoteMangaListSafe = remoteMangaList.orEmpty()

    fun mangaCompositeKey(manga: BackupManga): String = "${manga.source}|${manga.url}"

    val localMangaMap = localMangaListSafe.associateBy { mangaCompositeKey(it) }
    val remoteMangaMap = remoteMangaListSafe.associateBy { mangaCompositeKey(it) }

    val localCategoriesMapByOrder = localCategories.associateBy { it.order }
    val remoteCategoriesMapByOrder = remoteCategories.associateBy { it.order }
    val mergedCategoriesMapByName = mergedCategories.associateBy { it.name }

    fun updateCategories(
        theManga: BackupManga,
        theMap: Map<Int, BackupCategory>,
    ): BackupManga =
        theManga.copy(
            categories =
                theManga.categories.mapNotNull {
                    theMap[it]?.let { category ->
                        mergedCategoriesMapByName[category.name]?.order
                    }
                },
        )

    val lastSyncTime = lastSyncMs.milliseconds.inWholeSeconds

    val mergedList =
        (localMangaMap.keys + remoteMangaMap.keys).distinct().mapNotNull { compositeKey ->
            val local = localMangaMap[compositeKey]
            val remote = remoteMangaMap[compositeKey]
            when {
                local != null && remote == null -> {
                    if (lastSyncTime == 0L || local.lastModifiedAt > lastSyncTime) {
                        updateCategories(local, localCategoriesMapByOrder)
                    } else {
                        null
                    }
                }

                local == null && remote != null -> {
                    if (lastSyncTime == 0L || remote.lastModifiedAt > lastSyncTime) {
                        updateCategories(remote, remoteCategoriesMapByOrder)
                    } else {
                        null
                    }
                }

                local != null && remote != null -> {
                    if (local.version >= remote.version) {
                        updateCategories(
                            local.copy(
                                chapters =
                                    mergeChapters(
                                        local.chapters,
                                        remote.chapters,
                                        lastSyncTime,
                                        syncingChapters,
                                    ),
                            ),
                            localCategoriesMapByOrder,
                        )
                    } else {
                        updateCategories(
                            remote.copy(
                                chapters =
                                    mergeChapters(
                                        local.chapters,
                                        remote.chapters,
                                        lastSyncTime,
                                        syncingChapters,
                                    ),
                            ),
                            remoteCategoriesMapByOrder,
                        )
                    }
                }

                else -> {
                    null
                }
            }
        }
    return mergedList
}

fun mergeChapters(
    localChapters: List<BackupChapter>,
    remoteChapters: List<BackupChapter>,
    lastSyncTime: Long,
    syncingChapters: Boolean,
): List<BackupChapter> {
    if (!syncingChapters) {
        return remoteChapters
    }

    fun chapterCompositeKey(chapter: BackupChapter): String = chapter.url

    val localChapterMap = localChapters.associateBy { chapterCompositeKey(it) }
    val remoteChapterMap = remoteChapters.associateBy { chapterCompositeKey(it) }

    val mergedChapters =
        (localChapterMap.keys + remoteChapterMap.keys).distinct().mapNotNull { compositeKey ->
            val localChapter = localChapterMap[compositeKey]
            val remoteChapter = remoteChapterMap[compositeKey]
            when {
                localChapter != null && remoteChapter == null -> {
                    if (lastSyncTime == 0L || localChapter.lastModifiedAt > lastSyncTime) {
                        localChapter
                    } else {
                        null
                    }
                }

                localChapter == null && remoteChapter != null -> {
                    if (lastSyncTime == 0L || remoteChapter.lastModifiedAt > lastSyncTime) {
                        remoteChapter
                    } else {
                        null
                    }
                }

                localChapter != null && remoteChapter != null -> {
                    val chosenChapter =
                        if (localChapter.version >= remoteChapter.version) {
                            if (localChapters.size < remoteChapters.size) {
                                localChapter.copy(sourceOrder = remoteChapter.sourceOrder)
                            } else {
                                localChapter
                            }
                        } else {
                            remoteChapter
                        }
                    chosenChapter
                }

                else -> {
                    null
                }
            }
        }
    return mergedChapters
}

fun mergeCategoriesLists(
    lastSyncMs: Long,
    localCategoriesList: List<BackupCategory>?,
    remoteCategoriesList: List<BackupCategory>?,
): List<BackupCategory> {
    if (localCategoriesList == null) return remoteCategoriesList ?: emptyList()
    if (remoteCategoriesList == null) return localCategoriesList
    val result = mutableListOf<BackupCategory>()
    val processedLocals = mutableSetOf<BackupCategory>()

    val localMapByUid = localCategoriesList.filter { it.uid != 0L }.associateBy { it.uid }
    val localMapByName = localCategoriesList.associateBy { it.name }

    val lastSyncTime = lastSyncMs

    remoteCategoriesList.forEach { remote ->
        var localMatch: BackupCategory? = null
        if (remote.uid != 0L) {
            localMatch = localMapByUid[remote.uid]
        }
        if (localMatch == null) {
            localMatch = localMapByName[remote.name]
        }
        if (localMatch != null) {
            processedLocals.add(localMatch)
            if (localMatch.version >= remote.version) {
                result.add(localMatch)
            } else {
                if (remote.uid == 0L) {
                    remote.uid = localMatch.uid
                }
                result.add(remote)
            }
        } else {
            val remoteModifiedTimeMillis = remote.lastModifiedAt.seconds.inWholeMilliseconds
            if (lastSyncTime == 0L || remoteModifiedTimeMillis > lastSyncTime) {
                result.add(remote)
            }
        }
    }

    localCategoriesList.forEach { local ->
        if (local !in processedLocals) {
            val localModifiedTimeMillis = local.lastModifiedAt.seconds.inWholeMilliseconds
            if (lastSyncTime == 0L || localModifiedTimeMillis > lastSyncTime) {
                result.add(local)
            }
        }
    }

    return result.sortedBy { it.order }
}

fun mergeSourcesLists(
    localSources: List<BackupSource>?,
    remoteSources: List<BackupSource>?,
): List<BackupSource> {
    val localSourceMap = localSources?.associateBy { it.sourceId } ?: emptyMap()
    val remoteSourceMap = remoteSources?.associateBy { it.sourceId } ?: emptyMap()
    val mergedSources =
        (localSourceMap.keys + remoteSourceMap.keys).distinct().mapNotNull { sourceId ->
            val localSource = localSourceMap[sourceId]
            val remoteSource = remoteSourceMap[sourceId]
            when {
                localSource != null && remoteSource == null -> localSource
                remoteSource != null && localSource == null -> remoteSource
                else -> localSource
            }
        }
    return mergedSources
}

val DEVICE_NAME = "Suwayomi Server"

@Serializable
enum class SyncEventStatus { SYNC_STARTED, SYNC_SUCCESS, SYNC_FAILED, SYNC_ERROR, SYNC_CANCELLED }

@Serializable
data class SyncEvent(
    val event: SyncEventStatus,
    val device_id: String? = null,
    val device_Name: String? = null,
    val message: String? = null,
)

@Serializable
data class DeletedChapters(
    val deletedChapters: List<String>,
)

fun baseHeaders(apiKey: String, deviceId: String): Headers.Builder =
    Headers.Builder().add("X-API-Token", apiKey).add("X-Device-ID", deviceId).add("X-Device-Name", DEVICE_NAME)

fun renderReq(method: String, url: String, headers: Headers, ct: String?, bodyHex: String?): String {
    val sb = StringBuilder()
    sb.append("$method $url\n")
    for (i in 0 until headers.size) sb.append("${headers.name(i)}: ${headers.value(i)}\n")
    sb.append("ct: ${ct ?: "-"}\n")
    sb.append("body: ${bodyHex ?: "-"}")
    return sb.toString()
}

fun reqResult(f: () -> String): String =
    try {
        f()
    } catch (e: IllegalArgumentException) {
        "EXC|IllegalArgumentException"
    }

fun backupBody(b: Backup): RequestBody =
    Class.forName("suwayomi.tachidesk.global.impl.sync.BackupRequestBody")
        .getConstructor(Backup::class.java, ProtoBuf::class.java, java.lang.Boolean.TYPE)
        .newInstance(b, ProtoBuf, true) as RequestBody

fun mergeRequest(host: String, apiKey: String, deviceId: String, cursor: Long, full: Boolean, pendingDeleted: Set<String>, backup: Backup): String {
    val headers =
        baseHeaders(apiKey, deviceId)
            .add("X-Sync-Cursor", cursor.toString())
            .add("X-Sync-Full", full.toString())
            .add("Content-Encoding", "gzip")
    if (pendingDeleted.isNotEmpty()) {
        headers.add("X-Sync-Deleted-Categories", pendingDeleted.joinToString(","))
    }
    return renderReq("POST", "$host/api/sync/v2/merge", headers.build(), backupBody(backup).contentType().toString(), null)
}

fun pullRequest(host: String, apiKey: String, deviceId: String, lastETag: String): String {
    val headersBuilder = baseHeaders(apiKey, deviceId)
    if (lastETag != "") headersBuilder.add("If-None-Match", lastETag)
    return renderReq("GET", "$host/api/sync/content", headersBuilder.build(), null, null)
}

fun pushRequest(host: String, apiKey: String, deviceId: String, eTag: String, backup: Backup): String {
    val headersBuilder = baseHeaders(apiKey, deviceId).add("Content-Encoding", "gzip")
    if (eTag.isNotEmpty()) headersBuilder.add("If-Match", eTag)
    return renderReq("PUT", "$host/api/sync/content", headersBuilder.build(), backupBody(backup).contentType().toString(), null)
}

fun deletionsJson(sent: List<String>): String {
    val base = "suwayomi.tachidesk.global.impl.sync.SyncYomiSyncService"
    val cls = Class.forName("$base\$DeletedChapters")
    val ctor = cls.getDeclaredConstructor(java.util.List::class.java)
    ctor.isAccessible = true
    val ser = Class.forName("$base\$DeletedChapters\$\$serializer").getField("INSTANCE").get(null) as kotlinx.serialization.SerializationStrategy<Any>
    return Json.encodeToString(ser, ctor.newInstance(sent))
}

fun deletionsRequest(host: String, apiKey: String, deviceId: String, sent: List<String>): String {
    if (sent.isEmpty()) return "NONE"
    val json = deletionsJson(sent)
    val body = json.toRequestBody("application/json; charset=utf-8".toMediaType())
    return renderReq("POST", "$host/api/sync/v2/deletions", baseHeaders(apiKey, deviceId).build(), body.contentType().toString(), hex(json.toByteArray(Charsets.UTF_8)))
}

fun eventJson(status: String, deviceId: String, message: String?): String {
    val base = "suwayomi.tachidesk.global.impl.sync.SyncYomiSyncService"
    val statusCls = Class.forName("$base\$SyncEventStatus")
    val statusVal = statusCls.enumConstants.first { (it as Enum<*>).name == status }
    val cls = Class.forName("$base\$SyncEvent")
    val ctor = cls.getDeclaredConstructor(statusCls, String::class.java, String::class.java, String::class.java)
    ctor.isAccessible = true
    val ser = Class.forName("$base\$SyncEvent\$\$serializer").getField("INSTANCE").get(null) as kotlinx.serialization.SerializationStrategy<Any>
    return Json.encodeToString(ser, ctor.newInstance(statusVal, deviceId, DEVICE_NAME, message))
}

fun eventRequest(host: String, apiKey: String, deviceId: String, status: String, message: String?): String {
    val json = eventJson(status, deviceId, message)
    val body = json.toRequestBody("application/json; charset=utf-8".toMediaType())
    return renderReq("POST", "$host/api/sync/event", baseHeaders(apiKey, deviceId).build(), body.contentType().toString(), hex(json.toByteArray(Charsets.UTF_8)))
}

fun probeRequest(host: String, apiKey: String, deviceId: String): String =
    renderReq("GET", "$host/api/sync/v2/capabilities", baseHeaders(apiKey, deviceId).build(), null, null)

fun resp(code: Int, headerBlock: String, body: ByteArray): Response {
    val hb = Headers.Builder()
    headerBlock.split("\n").filter { it.isNotEmpty() }.forEach { line ->
        val i = line.indexOf(": ")
        hb.add(line.substring(0, i), line.substring(i + 2))
    }
    return Response.Builder()
        .request(Request.Builder().url("http://localhost/").build())
        .protocol(Protocol.HTTP_1_1)
        .code(code)
        .message("m")
        .headers(hb.build())
        .body(body.toResponseBody("application/octet-stream".toMediaType()))
        .build()
}

fun mergeResponse(response: Response): String {
    if (!response.isSuccessful) {
        val responseBody = response.body.string()
        return "ERR|Failed to sync: ${response.code} $responseBody"
    }
    val bytes = response.body.bytes()
    val remote =
        try {
            ProtoBuf.decodeFromByteArray(Backup.serializer(), bytes)
        } catch (e: SerializationException) {
            return "BAD"
        }
    val cursor = response.headers["X-Sync-Cursor"]?.toLongOrNull() ?: return "ERR|Missing X-Sync-Cursor"
    val changed = response.headers["X-Sync-Changed"]?.toBoolean() ?: true
    val fullRequested = response.headers["X-Sync-Full-Requested"]?.toBoolean() ?: false
    return "OK|$cursor|$changed|$fullRequested|${hex(pb(remote))}"
}

fun pullResponse(response: Response, lastETag: String): String {
    if (response.code == 304) {
        if (lastETag.isEmpty()) return "EXC|IllegalArgumentException"
        return "NOTMOD|$lastETag"
    } else if (response.code == 404) {
        return "MISSING"
    }
    if (response.isSuccessful) {
        val newETag = response.headers["ETag"]?.takeIf { it.isNotEmpty() } ?: return "ERR|Missing ETag"
        val byteArray = response.body.bytes()
        return try {
            val backup = ProtoBuf.decodeFromByteArray(Backup.serializer(), byteArray)
            "OK|$newETag|${hex(pb(backup))}"
        } catch (e: SerializationException) {
            "BAD"
        }
    } else {
        val responseBody = response.body.string()
        return "ERR|Failed to download sync data: $responseBody"
    }
}

fun pushResponse(response: Response): String {
    return if (response.isSuccessful) {
        val newETag = response.headers["ETag"]?.takeIf { it.isNotEmpty() } ?: return "ERR|Missing ETag"
        "OK|$newETag"
    } else if (response.code == 412) {
        "FALSE"
    } else {
        response.body.string()
        "FALSE"
    }
}

fun probeResponse(code: Int): String =
    when (code) {
        200 -> "1"
        404 -> "0"
        else -> "ERR|Failed to probe server capabilities: $code"
    }

fun emit() {
    val longs = listOf(0L, 1L, -1L, 999L, 1000L, -999L, -1000L, 1500L, 4611686018427L, 4611686018427999L, 4611686018428000L, 4611686018427387903L, -4611686018427387903L, 4611686018427387904L, Long.MAX_VALUE, Long.MIN_VALUE, 9223372036854L, 1700000000123L)
    for (v in longs) {
        row("secs_of_millis", v.toString(), v.milliseconds.inWholeSeconds.toString())
    }
    val secs = listOf(0L, 1L, -1L, 4611686018L, 4611686019L, -4611686018L, -4611686019L, 4611686018427387L, 4611686018427388L, 9223372036854775L, 9223372036854776L, Long.MAX_VALUE, Long.MIN_VALUE, 1700000000L)
    for (v in secs) {
        row("millis_of_secs", v.toString(), v.seconds.inWholeMilliseconds.toString())
    }

    val longStrs = listOf("", "+", "-", "0", "-0", "+0", "+5", "123", "-42", "9223372036854775807", "9223372036854775808", "-9223372036854775808", "-9223372036854775809", " 5", "5 ", "1_000", "0x1F", "٣٤", "１２", "𝟓", "١٢٣", "+-1", "12a", "1 ", "00000000000000000000042")
    for (s in longStrs) {
        row("java_long", s, s.toLongOrNull()?.toString() ?: "null")
    }
    val boolStrs = listOf("true", "TRUE", "True", "tRuE", "false", "", " true", "true ", "yes", "1", "truee")
    for (s in boolStrs) {
        row("java_bool", s, s.toBoolean().toString())
    }

    val deltaBase = listOf(
        m("/old", lastModifiedAt = 10, chapters = listOf(c("/old/1", lastModifiedAt = 10))),
        m("/touched", lastModifiedAt = 50, chapters = listOf(c("/touched/1", lastModifiedAt = 10), c("/touched/2", lastModifiedAt = 50))),
        m("/chapter-only", lastModifiedAt = 10, chapters = listOf(c("/chapter-only/1", lastModifiedAt = 60))),
        m("/boundary", lastModifiedAt = 40),
    )
    val deltaCases = listOf<Pair<Long, () -> List<BackupManga>>>(
        40L to { deltaBase },
        0L to { listOf(m("/a", lastModifiedAt = 0, chapters = listOf(c("/a/1", lastModifiedAt = 0))), m("/b", lastModifiedAt = 5)) },
        -5L to { listOf(m("/neg", lastModifiedAt = -6, chapters = listOf(c("/neg/1", lastModifiedAt = -5)))) },
        Long.MAX_VALUE to { deltaBase },
        1L to { emptyList<BackupManga>() },
        60L to { listOf(m("/📚 漫画", lastModifiedAt = 1, chapters = listOf(c("/é/😀", lastModifiedAt = 60), c("/é/ok", lastModifiedAt = 59)))) },
    )
    val deltaClass = Class.forName("suwayomi.tachidesk.global.impl.sync.SyncDeltaKt")
    val changedSince = deltaClass.getDeclaredMethod("changedSince", java.util.List::class.java, java.lang.Long.TYPE)
    for ((i, case) in deltaCases.withIndex()) {
        val since = case.first
        val inputBytes = pb(Backup(backupManga = case.second()))
        val out = changedSince.invoke(null, unpb(inputBytes).backupManga, since) as List<BackupManga>
        row("changed_since", "case$i", since.toString(), inputBytes, pb(Backup(backupManga = out)))
    }

    val historyFn = deltaClass.getDeclaredMethod("hasNewerHistory", java.util.Map::class.java, BackupManga::class.java)
    val historyCases = listOf(
        Triple("newer", "/c1=100", listOf(BackupHistory(url = "/c1", lastRead = 200_000))),
        Triple("equal", "/c1=100", listOf(BackupHistory(url = "/c1", lastRead = 100_000))),
        Triple("unread-locally", "/c1=100", listOf(BackupHistory(url = "/c2", lastRead = 1_000))),
        Triple("no-local-map", "", listOf(BackupHistory(url = "/c1", lastRead = 1))),
        Triple("sub-second", "/c1=5", listOf(BackupHistory(url = "/c1", lastRead = 5_999))),
        Triple("zero-read", "/c1=0", listOf(BackupHistory(url = "/c1", lastRead = 0))),
        Triple("unicode-key", "/é😀=3", listOf(BackupHistory(url = "/é😀", lastRead = 4_000))),
        Triple("negative-read", "/c1=-1", listOf(BackupHistory(url = "/c1", lastRead = -2_000))),
        Triple("huge-read", "/c1=9223372036854775807", listOf(BackupHistory(url = "/c1", lastRead = Long.MAX_VALUE))),
        Triple("huge-read-clamped", "/c1=4611686018427", listOf(BackupHistory(url = "/c1", lastRead = Long.MAX_VALUE))),
    )
    for ((name, local, hist) in historyCases) {
        val localMap = local.split("|").filter { it.isNotEmpty() }.associate { entry ->
            val i = entry.lastIndexOf('=')
            entry.substring(0, i) to entry.substring(i + 1).toLong()
        }
        val remote = BackupManga(source = 1, url = "/m", history = hist)
        val result = historyFn.invoke(null, localMap, remote) as Boolean
        row("newer_history", name, local, hist.single().url, hist.single().lastRead.toString(), result.toString())
    }

    val keyFn = deltaClass.getDeclaredMethod("chapterTombstoneKey", java.lang.Long.TYPE, String::class.java, String::class.java)
    val keyCases = listOf(
        Triple(9999999999L, "/manga/01", "/manga/01/ch01"),
        Triple(7L, "/manga/t\"a" + 1.toChar().toString(), "/c/x\n\t—"),
        Triple(-1L, "", ""),
        Triple(0L, "📚", "漫"),
        Triple(Long.MIN_VALUE, "a|b", "c" + 31.toChar().toString() + "d"),
    )
    for ((sid, mu, cu) in keyCases) {
        row("tombstone_key", sid.toString(), mu, cu, keyFn.invoke(null, sid, mu, cu) as String)
    }

    val deleteSets = listOf(
        listOf("a", "b"),
        listOf("9999999999|/manga/01" + 31.toChar().toString() + "/manga/01/ch01"),
        listOf("7|/manga/t\"a" + 1.toChar().toString(), "é😀\n\t—", ""),
        listOf(0.toChar().toString() + 31.toChar().toString() + "\\/"),
    )
    for (keys in deleteSets) {
        row("deleted_json", *keys.toTypedArray(), deletionsJson(keys))
    }

    val bodyCases = listOf(
        Backup(backupManga = listOf(m("/manga/a", "A"), m("/manga/b", "B")), backupCategories = listOf(cat("Cat", 1))),
        Backup(backupManga = (1..25).map { m("/manga/${it}", "${it}") }),
        Backup(backupManga = (1..5).map { m("/manga/${it}") }, backupCategories = listOf(cat("Cat", 1))),
        Backup(backupCategories = listOf(cat("Cat", 1))),
        Backup(),
        Backup(backupManga = listOf(m("📚/é", "漫画 😀", source = Long.MIN_VALUE, favorite = false, version = Long.MAX_VALUE))),
        Backup(backupSources = listOf(src("", 0L), src("S", -5L))),
    )
    for ((i, b) in bodyCases.withIndex()) {
        val raw = Buffer()
        val body = Class.forName("suwayomi.tachidesk.global.impl.sync.BackupRequestBody")
            .getConstructor(Backup::class.java, ProtoBuf::class.java, java.lang.Boolean.TYPE)
            .newInstance(b, ProtoBuf, false) as RequestBody
        body.writeTo(raw)
        row("request_body", "case$i", pb(b), raw.readByteArray())
    }

    val reqHost = "https://sync.example"
    row("req_merge", reqHost, "k3y!", "dev-1", "42", "true", mergeRequest(reqHost, "k3y!", "dev-1", 42, true, emptySet(), Backup()))
    row("req_merge", reqHost, "k3y!", "dev-1", "-7", "false", "9", "10", mergeRequest(reqHost, "k3y!", "dev-1", -7, false, setOf("9", "10"), Backup(backupManga = listOf(m("/a")))))
    row("req_merge", reqHost, "ключ", "dev-1", "0", "false", reqResult { mergeRequest(reqHost, "ключ", "dev-1", 0, false, emptySet(), Backup()) })
    row("req_pull", reqHost, "k3y!", "dev-1", "", pullRequest(reqHost, "k3y!", "dev-1", ""))
    row("req_pull", reqHost, "k3y!", "dev-1", "\"abc\"", pullRequest(reqHost, "k3y!", "dev-1", "\"abc\""))
    row("req_push", reqHost, "k3y!", "dev-1", "", pushRequest(reqHost, "k3y!", "dev-1", "", Backup(backupManga = listOf(m("/a")))))
    row("req_push", reqHost, "k3y!", "dev-1", "W/\"1\"", pushRequest(reqHost, "k3y!", "dev-1", "W/\"1\"", Backup(backupManga = listOf(m("/a")))))
    row("req_deletions", reqHost, "k3y!", "dev-1", deletionsRequest(reqHost, "k3y!", "dev-1", emptyList()))
    row("req_deletions", reqHost, "k3y!", "dev-1", "a|b" + 31.toChar().toString() + "c", "é😀", deletionsRequest(reqHost, "k3y!", "dev-1", listOf("a|b" + 31.toChar().toString() + "c", "é😀")))
    row("req_event", reqHost, "k3y!", "dev-1", "SYNC_FAILED", "0", "", eventRequest(reqHost, "k3y!", "dev-1", "SYNC_FAILED", null))
    row("req_event", reqHost, "k3y!", "dev-1", "SYNC_SUCCESS", "1", "", eventRequest(reqHost, "k3y!", "dev-1", "SYNC_SUCCESS", ""))
    row("req_event", reqHost, "k3y!", "dev-1", "SYNC_ERROR", "1", "boom \"q\"\né", eventRequest(reqHost, "k3y!", "dev-1", "SYNC_ERROR", "boom \"q\"\né"))
    row("req_probe", reqHost, "k3y!", "dev-1", probeRequest(reqHost, "k3y!", "dev-1"))

    for (code in listOf(200, 404, 500)) {
        row("resp_probe", code.toString(), probeResponse(code))
    }

    val mergeBody = pb(Backup(backupCategories = listOf(cat("Reading", 1, uid = 7))))
    val mergeBodyMore = pb(Backup(backupManga = listOf(m("/x", "X", version = 3, categories = listOf(1)))))
    val mergeCases = listOf(
        Triple(500, "", "boom".toByteArray()),
        Triple(200, "X-Sync-Cursor: 9\n", mergeBody),
        Triple(200, "X-Sync-Cursor: 5\nx-sync-cursor: 9\n", mergeBody),
        Triple(200, "X-Sync-Cursor: abc\n", mergeBody),
        Triple(200, "", mergeBody),
        Triple(200, "X-Sync-Cursor: -3\nX-Sync-Changed: TRUE\nX-Sync-Full-Requested: true\n", mergeBodyMore),
        Triple(200, "X-Sync-Cursor: 4\nX-Sync-Changed: no\n", byteArrayOf()),
        Triple(200, "X-Sync-Cursor: 4\n", byteArrayOf(0x0a, 0x05, 0x01)),
        Triple(200, "X-Sync-Cursor: 4611686018427387904\nX-Sync-Full-Requested: nope\n", mergeBodyMore),
    )
    for ((code, hdrs, body) in mergeCases) {
        row("resp_merge", code.toString(), hdrs, body, mergeResponse(resp(code, hdrs, body)))
    }

    val pullInputs = listOf(
        Triple("\"a\"", 304, Pair("", byteArrayOf())),
        Triple("", 304, Pair("", byteArrayOf())),
        Triple("", 404, Pair("", byteArrayOf())),
        Triple("", 200, Pair("ETag: \"e1\"\n", mergeBody)),
        Triple("old", 200, Pair("ETag: \n", mergeBody)),
        Triple("old", 200, Pair("", mergeBody)),
        Triple("old", 200, Pair("ETag: \"e1\"\netag: \"e2\"\n", byteArrayOf(0x0a, 0x05, 0x01))),
        Triple("old", 412, Pair("ETag: \"z\"\n", "precondition".toByteArray())),
        Triple("old", 500, Pair("", "boom".toByteArray())),
    )
    for ((last, code, rest) in pullInputs) {
        val (hdrs, body) = rest
        row("resp_pull", last, code.toString(), hdrs, body, pullResponse(resp(code, hdrs, body), last))
    }

    val pushCases = listOf(
        Triple(200, "ETag: \"n1\"\n", byteArrayOf()),
        Triple(200, "", byteArrayOf()),
        Triple(200, "ETag: \n", byteArrayOf()),
        Triple(412, "", "conflict".toByteArray()),
        Triple(500, "ETag: \"x\"\n", "boom".toByteArray()),
        Triple(204, "ETag: \"n2\"\netag: \"n3\"\n", byteArrayOf()),
    )
    for ((code, hdrs, body) in pushCases) {
        row("resp_push", code.toString(), hdrs, body, pushResponse(resp(code, hdrs, body)))
    }
}

val mergeCaseDefs = listOf<Triple<String, Pair<Long, Boolean>, Pair<Backup?, Backup?>>>(
    Triple("nulls", 0L to true, null to null),
    Triple("local-only-first-sync", 0L to true, Backup(backupManga = listOf(m("/a", lastModifiedAt = 10))) to null),
    Triple("local-only-dropped", 5000L to true, Backup(backupManga = listOf(m("/keep", lastModifiedAt = 10), m("/drop", lastModifiedAt = 3))) to Backup()),
    Triple("remote-only-timed", 20000L to true, null to Backup(backupManga = listOf(m("/r", lastModifiedAt = 50), m("/old", lastModifiedAt = 1)))),
    Triple("both-local-newer", 0L to true,
        Backup(backupManga = listOf(m("/x", version = 3, categories = listOf(1), chapters = listOf(c("/c1", version = 1), c("/c2", version = 2))))) to
        Backup(backupManga = listOf(m("/x", title = "remote", version = 2, chapters = listOf(c("/c2", version = 1), c("/c3", version = 1)))))),
    Triple("both-remote-newer", 0L to true,
        Backup(backupManga = listOf(m("/x", title = "local", version = 1))) to
        Backup(backupManga = listOf(m("/x", title = "remote", version = 5)))),
    Triple("both-equal-local-wins", 0L to true,
        Backup(backupManga = listOf(m("/x", title = "local", version = 2))) to
        Backup(backupManga = listOf(m("/x", title = "remote", version = 2)))),
    Triple("chapters-first-sync", 0L to true,
        Backup(backupManga = listOf(m("/m", version = 1, chapters = listOf(c("/c1", version = 1), c("/c2", version = 2))))) to
        Backup(backupManga = listOf(m("/m", version = 1, chapters = listOf(c("/c1", version = 2), c("/c3", version = 1)))))),
    Triple("chapters-tombstones", 10000L to true,
        Backup(backupManga = listOf(m("/m", version = 1, chapters = listOf(c("/l-only", lastModifiedAt = 5), c("/l-new", lastModifiedAt = 20))))) to
        Backup(backupManga = listOf(m("/m", version = 1, chapters = listOf(c("/r-old", lastModifiedAt = 5), c("/r-new", lastModifiedAt = 20)))))),
    Triple("chapters-source-order", 0L to true,
        Backup(backupManga = listOf(m("/m", version = 1, chapters = listOf(c("/c1", version = 3, sourceOrder = 1))))) to
        Backup(backupManga = listOf(m("/m", version = 1, chapters = listOf(c("/c1", version = 1, sourceOrder = 7), c("/c2", version = 1, sourceOrder = 8)))))),
    Triple("chapters-source-order-remote-newer", 0L to true,
        Backup(backupManga = listOf(m("/m", version = 1, chapters = listOf(c("/c1", version = 1, sourceOrder = 1))))) to
        Backup(backupManga = listOf(m("/m", version = 1, chapters = listOf(c("/c1", version = 3, sourceOrder = 7), c("/c2", version = 1, sourceOrder = 8)))))),
    Triple("chapters-not-syncing", 0L to false,
        Backup(backupManga = listOf(m("/m", version = 1, chapters = listOf(c("/c1", version = 9))))) to
        Backup(backupManga = listOf(m("/m", version = 1, chapters = listOf(c("/c2", version = 1)))))),
    Triple("category-uid-match", 0L to true,
        Backup(backupCategories = listOf(cat("Reading", 1, uid = 7, version = 1))) to
        Backup(backupCategories = listOf(cat("Reading2", 2, uid = 7, version = 2)))),
    Triple("category-name-fallback-keeps-local-uid", 0L to true,
        Backup(backupCategories = listOf(cat("Favs", 0, uid = 9, version = 1))) to
        Backup(backupCategories = listOf(cat("Favs", 3, uid = 0, version = 4)))),
    Triple("category-local-version-kept", 0L to true,
        Backup(backupCategories = listOf(cat("Favs", 0, uid = 9, version = 5))) to
        Backup(backupCategories = listOf(cat("Favs", 3, uid = 0, version = 4)))),
    Triple("category-tombstones", 2000L to true,
        Backup(backupCategories = listOf(cat("Only", 4, lastModifiedAt = 5), cat("Old", 5, lastModifiedAt = 1))) to
        Backup(backupCategories = listOf(cat("RemoteNew", 6, lastModifiedAt = 3), cat("RemoteOld", 7, lastModifiedAt = 1)))),
    Triple("category-first-sync-sorted", 0L to true,
        Backup(backupCategories = listOf(cat("C", 3), cat("A", -1), cat("B", 3, uid = 2), cat("D", 0))) to
        Backup(backupCategories = listOf(cat("E", 1), cat("F", 3)))),
    Triple("category-null-local-unsorted", 0L to true,
        null to Backup(backupCategories = listOf(cat("Z", 3), cat("Y", 1)))),
    Triple("category-null-remote-unsorted", 0L to true,
        Backup(backupCategories = listOf(cat("Z", 3), cat("Y", 1))) to null),
    Triple("manga-category-remap", 0L to true,
        Backup(backupCategories = listOf(cat("A", 1, version = 2), cat("B", 2, version = 2)), backupManga = listOf(m("/m", version = 1, categories = listOf(1, 2, 9)))) to
        Backup(backupCategories = listOf(cat("B", 5, version = 1), cat("A", 7, version = 1)), backupManga = listOf(m("/m", version = 1, categories = listOf(5, 7))))),
    Triple("sources", 0L to true,
        Backup(backupSources = listOf(src("S1", 1), src("S3", 3))) to
        Backup(backupSources = listOf(src("S1 remote", 1), src("S2", 2)))),
    Triple("duplicate-keys-last-wins", 0L to true,
        Backup(backupManga = listOf(m("/d", title = "first", version = 1), m("/e", version = 1), m("/d", title = "second", version = 2))) to
        Backup(backupManga = listOf(m("/f", version = 1), m("/d", title = "remote-d", version = 1)))),
    Triple("negative-and-sub-second-sync", -1L to true,
        Backup(backupManga = listOf(m("/a", lastModifiedAt = 0))) to
        Backup(backupManga = listOf(m("/b", lastModifiedAt = 0)))),
    Triple("sub-second-sync", 999L to true,
        Backup(backupManga = listOf(m("/a", lastModifiedAt = 0, chapters = listOf(c("/a1", lastModifiedAt = 0))))) to
        Backup(backupManga = listOf(m("/b", lastModifiedAt = 0, chapters = listOf(c("/b1", lastModifiedAt = 0)))))),
    Triple("huge-values", Long.MAX_VALUE to true,
        Backup(backupManga = listOf(m("/h", version = Long.MAX_VALUE, lastModifiedAt = Long.MAX_VALUE, chapters = listOf(c("/h1", version = Long.MIN_VALUE, lastModifiedAt = Long.MAX_VALUE, sourceOrder = Int.MIN_VALUE))))) to
        Backup(backupManga = listOf(m("/h", version = Long.MAX_VALUE, chapters = listOf(c("/h1", version = Long.MAX_VALUE, sourceOrder = Int.MAX_VALUE)))))),
    Triple("unicode-and-empty", 0L to true,
        Backup(backupManga = listOf(m("", "📚", version = 1), m("/é", "漫画", version = 2, categories = listOf(-3)), m("", "", version = 4)), backupCategories = listOf(cat("", -3, version = 1), cat("😀", 0, uid = 1))) to
        Backup(backupManga = listOf(m("/é", "remote", version = 1, categories = listOf(0)), m("", "x", version = 5)), backupCategories = listOf(cat("😀", 2, uid = 1, version = 9)))),
    Triple("negative-orders-and-uids", 0L to true,
        Backup(backupCategories = listOf(cat("N", -2147483648, uid = -1), cat("M", 2147483647, uid = 4))) to
        Backup(backupCategories = listOf(cat("N", -2147483647, uid = -1, version = 3), cat("M", 1, uid = 0, version = 1)))),
)

fun emitMerge() {
    for ((name, sy, pair) in mergeCaseDefs) {
        val (lastSyncMs, syncing) = sy
        val (local0, remote0) = pair
        val localBytes = local0?.let { pb(it) }
        val remoteBytes = remote0?.let { pb(it) }
        val local = localBytes?.let { unpb(it) }
        val remote = remoteBytes?.let { unpb(it) }
        val merged = mergeSyncDataV(local, remote, lastSyncMs, syncing)
        row("merge", name, lastSyncMs.toString(), if (syncing) "1" else "0", if (local != null) "1" else "0", localBytes ?: ByteArray(0), if (remote != null) "1" else "0", remoteBytes ?: ByteArray(0), pb(merged))
    }
}

emit()
emitMerge()
val outDir = File("tests/fixtures/syncyomi")
outDir.mkdirs()
File(outDir, "kotlin.tsv").writeText(rows.joinToString("\n") + "\n")
println("rows=" + rows.size)
