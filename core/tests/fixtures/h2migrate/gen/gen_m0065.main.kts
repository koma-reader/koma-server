import java.io.File
import java.net.HttpURLConnection
import java.net.ServerSocket
import java.net.URI
import java.nio.file.Files
import java.nio.file.Path
import java.nio.file.Paths
import java.nio.file.StandardCopyOption
import java.sql.Connection
import java.sql.DriverManager
import java.sql.Statement
import java.sql.Types

val outDir = Paths.get("rust/core/tests/fixtures/h2migrate")
val stableJar = Paths.get(
    System.getenv("STABLE_JAR") ?: "C:/Program Files/Suwayomi-Server/bin/Suwayomi-Server.jar",
)
val previewJar = Paths.get(
    System.getenv("PREVIEW_JAR") ?: "server/build/Suwayomi-Server-v2.4.2512.jar",
)
val adminUser = "migratedAdmin"
val adminPass = "s3cret!Pass"

val tables = listOf(
    "USERACCOUNT", "USERROLES", "USERPERMISSIONS", "USERSETTINGS", "USERCODE", "USERCODEPERMISSIONS",
    "EXTENSIONSTORE", "EXTENSION", "SOURCE", "SOURCEMETA", "GLOBALMETA",
    "MANGA", "MANGAUSER", "MANGAMETA", "CHAPTER", "CHAPTERUSER", "CHAPTERMETA", "PAGE",
    "CATEGORY", "CATEGORYMETA", "CATEGORYMANGA", "TRACKRECORD", "TRACKSEARCH",
)

fun esc(s: String): String {
    val sb = StringBuilder("\"")
    var i = 0
    while (i < s.length) {
        val c = s[i]
        when {
            c == '"' -> sb.append("\\\"")
            c == '\\' -> sb.append("\\\\")
            c == '\n' -> sb.append("\\n")
            c == '\r' -> sb.append("\\r")
            c == '\t' -> sb.append("\\t")
            c.code < 0x20 -> sb.append("\\u%04x".format(c.code))
            Character.isHighSurrogate(c) && i + 1 < s.length && Character.isLowSurrogate(s[i + 1]) -> {
                sb.append(c)
                sb.append(s[i + 1])
                i++
            }
            Character.isSurrogate(c) -> sb.append('\uFFFD')
            else -> sb.append(c)
        }
        i++
    }
    sb.append('"')
    return sb.toString()
}

fun json(v: Any?): String =
    when (v) {
        null -> "null"
        is Boolean -> if (v) "1" else "0"
        is Float -> v.toDouble().toString()
        is Double -> v.toString()
        is Number -> v.toString()
        is String -> esc(v)
        else -> esc(v.toString())
    }

fun Connection.bind(st: java.sql.PreparedStatement, args: Array<out Any?>) {
    args.forEachIndexed { i, a ->
        if (a == null) st.setNull(i + 1, Types.OTHER) else st.setObject(i + 1, a)
    }
}

fun Connection.run(sql: String, vararg args: Any?) {
    prepareStatement(sql).use { st ->
        bind(st, args)
        st.executeUpdate()
    }
}

fun Connection.insert(sql: String, vararg args: Any?): Int =
    prepareStatement(sql, Statement.RETURN_GENERATED_KEYS).use { st ->
        bind(st, args)
        st.executeUpdate()
        st.generatedKeys.use { rs ->
            rs.next()
            rs.getInt(1)
        }
    }

fun freePort(): Int = ServerSocket(0).use { it.localPort }

fun startServer(jar: Path, root: Path, port: Int): Process {
    val cmd = listOf(
        "java",
        "-Dsuwayomi.tachidesk.config.server.rootDir=${root.toAbsolutePath()}",
        "-Dsuwayomi.tachidesk.config.server.port=$port",
        "-Dsuwayomi.tachidesk.config.server.webUIEnabled=false",
        "-Dsuwayomi.tachidesk.config.server.systemTrayEnabled=false",
        "-Dsuwayomi.tachidesk.config.server.initialOpenInBrowserEnabled=false",
        "-Dsuwayomi.tachidesk.config.server.autoDownloadNewChapters=false",
        "-Dsuwayomi.tachidesk.config.server.globalUpdateInterval=0",
        "-Dsuwayomi.tachidesk.config.server.authUsername=$adminUser",
        "-Dsuwayomi.tachidesk.config.server.authPassword=$adminPass",
        "-jar",
        jar.toAbsolutePath().toString(),
    )
    return ProcessBuilder(cmd)
        .redirectErrorStream(true)
        .redirectOutput(root.resolve("server.log").toFile())
        .start()
}

fun waitUntilReady(port: Int, proc: Process, root: Path) {
    val deadline = System.currentTimeMillis() + 60_000
    while (System.currentTimeMillis() < deadline) {
        if (!proc.isAlive) {
            val log = root.resolve("server.log").toFile().takeIf { it.exists() }?.readText() ?: ""
            error("server exited early with code ${proc.exitValue()}:\n$log")
        }
        try {
            val conn = URI("http://127.0.0.1:$port/api/graphql").toURL().openConnection() as HttpURLConnection
            conn.requestMethod = "POST"
            conn.setRequestProperty("Content-Type", "application/json")
            conn.doOutput = true
            conn.connectTimeout = 1000
            conn.readTimeout = 2000
            conn.outputStream.use { it.write("""{"query":"{ __typename }"}""".toByteArray()) }
            val code = conn.responseCode
            conn.disconnect()
            if (code in 200..499) return
        } catch (_: Exception) {
        }
        Thread.sleep(300)
    }
    error("timed out waiting for server on port $port")
}

fun postGraphQL(port: Int, query: String): String {
    val conn = URI("http://127.0.0.1:$port/api/graphql").toURL().openConnection() as HttpURLConnection
    conn.requestMethod = "POST"
    conn.setRequestProperty("Content-Type", "application/json")
    conn.doOutput = true
    val payload = """{"query":${esc(query)}}"""
    conn.outputStream.use { it.write(payload.toByteArray(Charsets.UTF_8)) }
    val stream = if (conn.responseCode in 200..299) conn.inputStream else conn.errorStream
    val body = stream?.bufferedReader()?.readText() ?: ""
    val code = conn.responseCode
    conn.disconnect()
    require(code == 200 && !body.contains("\"errors\"")) { "GraphQL failed ($code): $body" }
    return body
}

fun stopServer(proc: Process) {
    proc.destroy()
    if (!proc.waitFor(15, java.util.concurrent.TimeUnit.SECONDS)) {
        proc.destroyForcibly()
        proc.waitFor(5, java.util.concurrent.TimeUnit.SECONDS)
    }
    Thread.sleep(500)
}

fun seedEdgeCases(dbBase: Path) {
    val url = "jdbc:h2:${dbBase.toAbsolutePath().toString().replace('\\', '/')}"
    DriverManager.getConnection(url, "", "").use { c ->
        val maxVer = c.createStatement().use { s ->
            s.executeQuery("SELECT MAX(VERSION) FROM MIGRATIONS").use { rs ->
                rs.next()
                rs.getInt(1)
            }
        }
        require(maxVer == 65) { "Expected M0065 from stable jar, got $maxVer" }

        val triggers = mutableListOf<String>()
        c.createStatement().use { s ->
            s.executeQuery("SELECT TRIGGER_NAME FROM INFORMATION_SCHEMA.TRIGGERS WHERE TRIGGER_SCHEMA = 'PUBLIC'").use { rs ->
                while (rs.next()) triggers.add(rs.getString(1))
            }
        }
        for (t in triggers) {
            c.run("DROP TRIGGER IF EXISTS \"$t\"")
        }

        val ext2 = c.insert("INSERT INTO EXTENSION(APK_NAME,NAME,PKG_NAME,VERSION_NAME,VERSION_CODE,LANG,IS_INSTALLED,HAS_UPDATE,IS_OBSOLETE,CLASS_NAME,STORE_INDEX_URL,EXTENSION_LIB,APK_URL,CONTENT_WARNING,JAR_URL) VALUES ('ext.apk','Example Ext','eu.example.stable','1.0',1,'en',TRUE,FALSE,FALSE,'ExtClass',NULL,'1.4','https://apk',0,NULL)")
        c.run("INSERT INTO SOURCE(ID,NAME,LANG,EXTENSION,CONTENT_WARNING) VALUES (100,'First Source','en',?,0)", ext2)
        c.run("INSERT INTO SOURCE(ID,NAME,LANG,EXTENSION,CONTENT_WARNING) VALUES (100,'Duplicate Source','en',?,1)", ext2)
        c.insert("INSERT INTO SOURCEMETA(META_KEY,\"VALUE\",SOURCE_REF) VALUES ('src_key','src_val',100)")

        val m1 = c.insert(
            "INSERT INTO MANGA(URL,TITLE,INITIALIZED,ARTIST,AUTHOR,DESCRIPTION,GENRE,STATUS,THUMBNAIL_URL,SOURCE,REAL_URL,LAST_FETCHED_AT,CHAPTERS_LAST_FETCHED_AT,THUMBNAIL_URL_LAST_FETCHED,UPDATE_STRATEGY,MEMO,IN_LIBRARY,IN_LIBRARY_AT,VIEWER,VIEWER_FLAGS,CHAPTER_FLAGS,VERSION,IS_SYNCING,LAST_MODIFIED_AT) " +
                "VALUES ('/m/lib','Library Mangá 😀',TRUE,'Artist','Author','Desc','Action',1,'https://thumb',100,'https://real',111,222,333,'ALWAYS_UPDATE','{\"k\":1}',TRUE,1700000000,2,5,3,4,FALSE,1700000100)",
        )
        val m2 = c.insert(
            "INSERT INTO MANGA(URL,TITLE,SOURCE,IN_LIBRARY,IN_LIBRARY_AT,VIEWER,VIEWER_FLAGS,CHAPTER_FLAGS,VERSION,IS_SYNCING,LAST_MODIFIED_AT) " +
                "VALUES ('/m/default','Unmodified Browse',100,FALSE,0,0,NULL,0,0,FALSE,0)",
        )
        val m3 = c.insert(
            "INSERT INTO MANGA(URL,TITLE,SOURCE,IN_LIBRARY,IN_LIBRARY_AT,VIEWER,VIEWER_FLAGS,CHAPTER_FLAGS,VERSION,IS_SYNCING,LAST_MODIFIED_AT) " +
                "VALUES ('/m/flags','Viewer Flags Only',0,FALSE,0,0,7,0,0,FALSE,999)",
        )
        c.insert("INSERT INTO MANGAMETA(META_KEY,\"VALUE\",MANGA_REF) VALUES ('note','hello 😀',?)", m1)

        val c1 = c.insert(
            "INSERT INTO CHAPTER(URL,NAME,DATE_UPLOAD,CHAPTER_NUMBER,SCANLATOR,SOURCE_ORDER,MANGA,IS_DOWNLOADED,PAGE_COUNT,FETCHED_AT,REAL_URL,MEMO,READ,BOOKMARK,LAST_PAGE_READ,LAST_READ_AT,KOREADER_HASH,VERSION,IS_SYNCING,LAST_MODIFIED_AT) " +
                "VALUES ('/c/1','Ch 1.5 😀',1700000000,1.5,'Scan',0,?,TRUE,20,1700000050,'https://c1','{}',TRUE,TRUE,12,1700000200,'deadbeef0123456789abcdef01234567',3,FALSE,1700000300)",
            m1,
        )
        c.insert(
            "INSERT INTO CHAPTER(URL,NAME,DATE_UPLOAD,CHAPTER_NUMBER,SCANLATOR,SOURCE_ORDER,MANGA,IS_DOWNLOADED,PAGE_COUNT,FETCHED_AT,REAL_URL,MEMO,READ,BOOKMARK,LAST_PAGE_READ,LAST_READ_AT,KOREADER_HASH,VERSION,IS_SYNCING,LAST_MODIFIED_AT) " +
                "VALUES ('/c/2','Hash Only',0,2.0,NULL,1,?,FALSE,-1,0,NULL,'{}',FALSE,FALSE,0,0,'0123456789abcdef0123456789abcdef',0,FALSE,444)",
            m1,
        )
        val c3 = c.insert(
            "INSERT INTO CHAPTER(URL,NAME,SOURCE_ORDER,MANGA,IS_DOWNLOADED,READ,BOOKMARK,LAST_PAGE_READ,LAST_READ_AT,KOREADER_HASH,VERSION,IS_SYNCING,LAST_MODIFIED_AT) " +
                "VALUES ('/c/3','lone\uD800end',2,?,FALSE,FALSE,FALSE,0,0,NULL,0,FALSE,0)",
            m1,
        )
        c.insert(
            "INSERT INTO CHAPTER(URL,NAME,SOURCE_ORDER,MANGA,IS_DOWNLOADED,READ,BOOKMARK,LAST_PAGE_READ,LAST_READ_AT,KOREADER_HASH,VERSION,IS_SYNCING,LAST_MODIFIED_AT) " +
                "VALUES ('/c/4','Downloaded Only',0,?,TRUE,FALSE,FALSE,0,0,NULL,0,FALSE,555)",
            m2,
        )
        c.insert("INSERT INTO CHAPTERMETA(META_KEY,\"VALUE\",CHAPTER_REF) VALUES ('ck','cv',?)", c1)
        c.insert("INSERT INTO PAGE(\"INDEX\",URL,IMAGE_URL,CHAPTER) VALUES (0,'/p/0','https://img',?)", c1)
        c.insert("INSERT INTO PAGE(\"INDEX\",URL,IMAGE_URL,CHAPTER) VALUES (1,'/p/1',NULL,?)", c3)

        val apiCatId = c.createStatement().use { s ->
            s.executeQuery("SELECT ID FROM CATEGORY WHERE NAME = 'API Reading'").use { rs ->
                require(rs.next()) { "API category not found" }
                rs.getInt(1)
            }
        }
        c.insert("INSERT INTO CATEGORYMETA(META_KEY,\"VALUE\",CATEGORY_REF) VALUES ('cat_k','cat_v',?)", apiCatId)
        c.run("INSERT INTO CATEGORYMANGA(CATEGORY,MANGA) VALUES (?,?)", apiCatId, m1)
        c.run("INSERT INTO CATEGORYMANGA(CATEGORY,MANGA) VALUES (?,?)", apiCatId, m3)

        c.insert(
            "INSERT INTO TRACKRECORD(MANGA_ID,SYNC_ID,REMOTE_ID,LIBRARY_ID,TITLE,LAST_CHAPTER_READ,TOTAL_CHAPTERS,STATUS,SCORE,REMOTE_URL,START_DATE,FINISH_DATE,\"PRIVATE\") " +
                "VALUES (?,1,987654321,42,'Tracked Title',10.5,50,1,8.5,'https://tracker/1',1000,2000,TRUE)",
            m1,
        )
        c.insert(
            "INSERT INTO TRACKSEARCH(TRACKER_ID,REMOTE_ID,TITLE,TOTAL_CHAPTERS,TRACKING_URL,COVER_URL,SUMMARY,PUBLISHING_STATUS,PUBLISHING_TYPE,START_DATE,LIBRARY_ID,LAST_CHAPTER_READ,STATUS,SCORE,STARTED_READING_DATE,FINISHED_READING_DATE,\"PRIVATE\",AUTHORS,ARTISTS) " +
                "VALUES (1,555,'First Search',10,'https://t','https://c','Sum','Ongoing','Manga','2020-01-01',NULL,1.0,1,7.0,0,0,FALSE,'A','B')",
        )
        c.insert(
            "INSERT INTO TRACKSEARCH(TRACKER_ID,REMOTE_ID,TITLE,TOTAL_CHAPTERS,TRACKING_URL,COVER_URL,SUMMARY,PUBLISHING_STATUS,PUBLISHING_TYPE,START_DATE,LIBRARY_ID,LAST_CHAPTER_READ,STATUS,SCORE,STARTED_READING_DATE,FINISHED_READING_DATE,\"PRIVATE\",AUTHORS,ARTISTS) " +
                "VALUES (1,555,'Duplicate Search',10,'https://t','https://c','Sum','Ongoing','Manga','2020-01-01',NULL,1.0,1,7.0,0,0,FALSE,'A','B')",
        )
        c.run("SHUTDOWN")
    }
}

fun dumpExpected(dbBase: Path, outJson: Path) {
    val url = "jdbc:h2:${dbBase.toAbsolutePath().toString().replace('\\', '/')};ACCESS_MODE_DATA=r"
    DriverManager.getConnection(url, "", "").use { c ->
        val maxVer = c.createStatement().use { s ->
            s.executeQuery("SELECT MAX(VERSION) FROM MIGRATIONS").use { rs ->
                rs.next()
                rs.getInt(1)
            }
        }
        require(maxVer == 68) { "Expected M0068 from preview jar, got $maxVer" }

        val sb = StringBuilder("{\n  \"admin_username\": ${esc(adminUser)},\n  \"admin_password\": ${esc(adminPass)},\n  \"tables\": {\n")
        tables.forEachIndexed { ti, table ->
            if (ti > 0) sb.append(",\n")
            sb.append("    ").append(esc(table.lowercase())).append(": [")
            val extra = if (table == "CATEGORY") " AND COLUMN_NAME <> 'DEFAULT_USER_ID'" else ""
            val cols = mutableListOf<String>()
            c.createStatement().use { s ->
                s.executeQuery("SELECT COLUMN_NAME FROM INFORMATION_SCHEMA.COLUMNS WHERE TABLE_SCHEMA='PUBLIC' AND TABLE_NAME='$table'$extra ORDER BY ORDINAL_POSITION").use { rs ->
                    while (rs.next()) cols.add(rs.getString(1))
                }
            }
            val select = cols.joinToString(",") { "\"$it\"" }
            c.createStatement().use { s ->
                s.executeQuery("SELECT $select FROM \"$table\" ORDER BY 1").use { rs ->
                    var first = true
                    while (rs.next()) {
                        if (!first) sb.append(",")
                        first = false
                        sb.append("\n      {")
                        cols.forEachIndexed { ci, col ->
                            if (ci > 0) sb.append(",")
                            sb.append(esc(col.lowercase())).append(":").append(json(rs.getObject(ci + 1)))
                        }
                        sb.append("}")
                    }
                }
            }
            sb.append("\n    ]")
        }
        sb.append("\n  },\n  \"identities\": {")
        c.createStatement().use { s ->
            s.executeQuery("SELECT TABLE_NAME, IDENTITY_BASE FROM INFORMATION_SCHEMA.COLUMNS WHERE TABLE_SCHEMA='PUBLIC' AND IS_IDENTITY = 'YES' ORDER BY TABLE_NAME").use { rs ->
                var first = true
                while (rs.next()) {
                    if (!first) sb.append(",")
                    first = false
                    sb.append("\n    ").append(esc(rs.getString(1).lowercase())).append(": ").append(rs.getLong(2))
                }
            }
        }
        sb.append("\n  }\n}\n")
        outJson.toFile().writeText(sb.toString(), Charsets.UTF_8)
    }
}

Files.createDirectories(outDir)
val scratch1 = Files.createTempDirectory("suwayomi-m0065-stable-")
val scratch2 = Files.createTempDirectory("suwayomi-m0065-preview-")
try {
    println("Starting stable jar $stableJar in $scratch1 ...")
    val port1 = freePort()
    val proc1 = startServer(stableJar, scratch1, port1)
    try {
        waitUntilReady(port1, proc1, scratch1)
        println(postGraphQL(port1, """mutation { createCategory(input: { name: "API Reading" }) { category { id name } } }"""))
        println(postGraphQL(port1, """mutation { setGlobalMeta(input: { meta: { key: "api_global", value: "from_v2373" } }) { meta { key value } } }"""))
        Thread.sleep(2500)
    } finally {
        stopServer(proc1)
    }

    val stableDbBase = scratch1.resolve("database")
    seedEdgeCases(stableDbBase)

    val fixturePath = outDir.resolve("m0065.mv.db")
    Files.copy(scratch1.resolve("database.mv.db"), fixturePath, StandardCopyOption.REPLACE_EXISTING)
    println("Copied M0065 fixture to $fixturePath (${Files.size(fixturePath)} bytes)")

    Files.copy(fixturePath, scratch2.resolve("database.mv.db"), StandardCopyOption.REPLACE_EXISTING)
    val migrationsXml = scratch1.resolve("settings/migrations.xml")
    if (Files.exists(migrationsXml)) {
        Files.createDirectories(scratch2.resolve("settings"))
        Files.copy(migrationsXml, scratch2.resolve("settings/migrations.xml"), StandardCopyOption.REPLACE_EXISTING)
    }
    println("Upgrading copy with preview jar $previewJar in $scratch2 ...")
    val port2 = freePort()
    val proc2 = startServer(previewJar, scratch2, port2)
    try {
        waitUntilReady(port2, proc2, scratch2)
        Thread.sleep(2500)
    } finally {
        stopServer(proc2)
    }

    val expectedPath = outDir.resolve("m0065-expected.json")
    dumpExpected(scratch2.resolve("database"), expectedPath)
    println("Wrote upstream-upgraded expected JSON to $expectedPath")
} finally {
    scratch1.toFile().deleteRecursively()
    scratch2.toFile().deleteRecursively()
}
