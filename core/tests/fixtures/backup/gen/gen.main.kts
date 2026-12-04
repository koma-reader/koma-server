import kotlinx.serialization.protobuf.ProtoBuf
import org.jetbrains.exposed.v1.core.SortOrder
import suwayomi.tachidesk.graphql.types.AuthMode
import suwayomi.tachidesk.graphql.types.CbzMediaType
import suwayomi.tachidesk.graphql.types.DatabaseType
import suwayomi.tachidesk.graphql.types.KoreaderSyncChecksumMethod
import suwayomi.tachidesk.graphql.types.KoreaderSyncConflictStrategy
import suwayomi.tachidesk.graphql.types.KoreaderSyncLegacyStrategy
import suwayomi.tachidesk.graphql.types.WebUIChannel
import suwayomi.tachidesk.graphql.types.WebUIFlavor
import suwayomi.tachidesk.graphql.types.WebUIInterface
import suwayomi.tachidesk.manga.impl.backup.proto.models.Backup
import suwayomi.tachidesk.manga.impl.backup.proto.models.BackupCategory
import suwayomi.tachidesk.manga.impl.backup.proto.models.BackupChapter
import suwayomi.tachidesk.manga.impl.backup.proto.models.BackupHistory
import suwayomi.tachidesk.manga.impl.backup.proto.models.BackupManga
import suwayomi.tachidesk.manga.impl.backup.proto.models.BackupServerSettings
import suwayomi.tachidesk.manga.impl.backup.proto.models.BackupSettingsDownloadConversionHeaderType
import suwayomi.tachidesk.manga.impl.backup.proto.models.BackupSettingsDownloadConversionType
import suwayomi.tachidesk.manga.impl.backup.proto.models.BackupSource
import suwayomi.tachidesk.manga.impl.backup.proto.models.BackupTracking
import suwayomi.tachidesk.manga.impl.backup.proto.models.BackupUserSettings
import java.io.File
import java.util.zip.GZIPOutputStream
import kotlin.time.Duration.Companion.hours
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.seconds

val chapterA = BackupChapter(
    url = "https://example.com/manga/1/chapter/1",
    name = "Chapter 1 ☕ 漫画",
    scanlator = "",
    read = true,
    bookmark = true,
    lastPageRead = 17,
    dateFetch = -1L,
    dateUpload = 0L,
    chapterNumber = 1.5F,
    sourceOrder = Int.MIN_VALUE,
    lastModifiedAt = Long.MIN_VALUE,
    version = 9L,
    memo = byteArrayOf(0x7B, 0x7D),
    meta = linkedMapOf("chapterKey" to "", "🎌" to "値"),
)

val chapterB = BackupChapter(
    chapterNumber = Float.NaN,
    read = false,
    bookmark = false,
    memo = byteArrayOf(),
)

val mangaA = BackupManga(
    source = Long.MIN_VALUE,
    url = "https://example.com/manga/1 🎌",
    title = "漫画 📚 café",
    artist = "Ünïcødé ✍",
    author = null,
    description = "",
    genre = listOf("Action", "", "ホラー"),
    status = -1,
    thumbnailUrl = "https://example.com/thumb 🌸.jpg",
    dateAdded = Long.MAX_VALUE,
    viewer = Int.MIN_VALUE,
    chapters = listOf(chapterA, chapterB),
    categories = listOf(0, -1, Int.MAX_VALUE),
    tracking = listOf(
        BackupTracking(
            syncId = 2,
            libraryId = Long.MAX_VALUE,
            mediaIdInt = -3,
            trackingUrl = "https://tracker.example/1",
            title = "Tracker 🎯",
            lastChapterRead = 123.456F,
            totalChapters = -7,
            score = 8.5F,
            status = 2,
            startedReadingDate = 1L,
            finishedReadingDate = -1L,
            private = true,
            mediaId = Long.MIN_VALUE,
        ),
        BackupTracking(),
        BackupTracking(syncId = 0, libraryId = 0, trackingUrl = "", title = "", score = -0.0F),
    ),
    favorite = false,
    chapterFlags = 4,
    viewer_flags = 0,
    history = listOf(
        BackupHistory(url = "https://example.com/manga/1/chapter/1", lastRead = -42L),
        BackupHistory(),
    ),
    updateStrategy = eu.kanade.tachiyomi.source.model.UpdateStrategy.ONLY_FETCH_ONCE,
    lastModifiedAt = Long.MIN_VALUE,
    version = Long.MAX_VALUE,
    initialized = true,
    meta = linkedMapOf("mangaKey" to "", "ключ" to "значение 🎌"),
)

val mangaDefaults = BackupManga()

val mangaMemo = BackupManga(
    source = 0L,
    url = "",
    memo = byteArrayOf(0x7B, 0x7D),
    favorite = true,
    initialized = false,
)

val categoryA = BackupCategory(
    name = "Category 🗂",
    order = -5,
    flags = 1,
    version = 2L,
    uid = Long.MIN_VALUE,
    lastModifiedAt = Long.MAX_VALUE,
    meta = linkedMapOf("catKey" to "catValue"),
)

val categoryDefaults = BackupCategory()

val sourceA = BackupSource(
    name = "Source 📡",
    sourceId = Long.MIN_VALUE,
    meta = linkedMapOf("srcKey" to ""),
)

val sourceDefaults = BackupSource()

val conversions = listOf(
    BackupSettingsDownloadConversionType(
        mimeType = "application/zip",
        target = "cbz",
        compressionLevel = 0.0,
        callTimeout = 1500.milliseconds,
        connectTimeout = 2.hours,
        headers = listOf(
            BackupSettingsDownloadConversionHeaderType(name = "User-Agent", value = ""),
            BackupSettingsDownloadConversionHeaderType(name = "", value = "值 🎌"),
        ),
    ),
    BackupSettingsDownloadConversionType(
        mimeType = "",
        target = "",
        compressionLevel = -1.25,
        headers = listOf(),
    ),
)

val serverSettings = BackupServerSettings(
    ip = "0.0.0.0",
    port = 4567,
    socksProxyEnabled = false,
    socksProxyVersion = 5,
    webUIFlavor = WebUIFlavor.CUSTOM,
    initialOpenInBrowserEnabled = true,
    webUIInterface = WebUIInterface.ELECTRON,
    webUIChannel = WebUIChannel.PREVIEW,
    webUIUpdateCheckInterval = 0.0,
    extensionRepos = listOf("repo1", "", "репо 🎌"),
    maxSourcesInParallel = -2,
    globalUpdateInterval = 24.5,
    basicAuthEnabled = true,
    authUsername = "üser",
    authPassword = "",
    maxLogFileSize = "10M",
    backupInterval = 0,
    opdsChapterSortOrder = SortOrder.DESC_NULLS_LAST,
    authMode = AuthMode.UI_LOGIN,
    downloadConversions = conversions,
    jwtAudience = "aud 🎌",
    koreaderSyncChecksumMethod = KoreaderSyncChecksumMethod.FILENAME,
    koreaderSyncStrategy = KoreaderSyncLegacyStrategy.RECEIVE,
    koreaderSyncPercentageTolerance = -0.0,
    jwtTokenExpiry = 90.seconds,
    jwtRefreshExpiry = 1.hours,
    databaseType = DatabaseType.POSTGRESQL,
    koreaderSyncStrategyForward = KoreaderSyncConflictStrategy.KEEP_REMOTE,
    koreaderSyncStrategyBackward = KoreaderSyncConflictStrategy.PROMPT,
    webUISubpath = "/ui",
    autoBackupIncludeManga = false,
    opdsCbzMimetype = CbzMediaType.COMPATIBLE,
    serveConversions = conversions,
    useHikariConnectionPool = true,
    kcefEnabled = false,
    syncDataManga = true,
    syncInterval = 300.seconds,
    extensionStores = listOf(),
    hikariMaxPoolSize = Int.MAX_VALUE,
    databaseSchema = "public",
    basicAuthUsername = "legacy",
    basicAuthPassword = "",
)

val userSettings = BackupUserSettings(
    excludeUnreadChapters = true,
    excludeNotStarted = false,
    autoDownloadNewChaptersLimit = -1,
    opdsItemsPerPage = 50,
    opdsChapterSortOrder = SortOrder.ASC_NULLS_FIRST,
    opdsCbzMimetype = CbzMediaType.LEGACY,
    koreaderSyncChecksumMethod = KoreaderSyncChecksumMethod.BINARY,
    koreaderSyncStrategyForward = KoreaderSyncConflictStrategy.DISABLED,
    koreaderSyncStrategyBackward = KoreaderSyncConflictStrategy.KEEP_LOCAL,
    koreaderSyncPercentageTolerance = 0.05,
    serveConversions = conversions,
    syncYomiEnabled = false,
    syncInterval = 45.seconds,
    syncYomiHost = "sync.example 🎌",
    syncYomiApiKey = "",
    syncDataManga = true,
    syncDataChapters = false,
    syncDataTracking = true,
    syncDataHistory = false,
    syncDataCategories = true,
)

val full = Backup(
    backupManga = listOf(mangaA, mangaDefaults, mangaMemo),
    backupCategories = listOf(categoryA, categoryDefaults),
    backupSources = listOf(sourceA, sourceDefaults),
    meta = linkedMapOf("fb0" to "", "ключ" to "значение 🎌"),
    serverSettings = serverSettings,
    userSettings = userSettings,
)

fun write(name: String, bytes: ByteArray) {
    File("$name.pb").writeBytes(bytes)
    GZIPOutputStream(File("$name.tachibk").outputStream()).use { it.write(bytes) }
}

val dir = File(System.getProperty("user.dir"))
check(dir.resolve("gen").isDirectory)
write("backup_full", ProtoBuf.encodeToByteArray(Backup.serializer(), full))
write("backup_empty", ProtoBuf.encodeToByteArray(Backup.serializer(), Backup()))
write(
    "backup_defaults",
    ProtoBuf.encodeToByteArray(
        Backup.serializer(),
        Backup(
            backupManga = listOf(BackupManga()),
            backupCategories = listOf(BackupCategory()),
            backupSources = listOf(BackupSource()),
        ),
    ),
)
println("wrote fixtures to ${dir.absolutePath}")