import java.io.File
import java.io.StringReader
import java.nio.file.Files
import java.nio.file.Paths
import java.sql.Connection
import java.sql.DriverManager
import java.sql.Statement
import java.sql.Types
import org.h2.tools.RunScript

val outDir = Paths.get("rust/core/tests/fixtures/h2migrate")
val dbBase = outDir.resolve("database")
val dbFile = Paths.get("$dbBase.mv.db")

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

val tables = listOf(
    "USERACCOUNT", "USERROLES", "USERPERMISSIONS", "USERSETTINGS", "USERCODE", "USERCODEPERMISSIONS",
    "EXTENSIONSTORE", "EXTENSION", "SOURCE", "SOURCEMETA", "GLOBALMETA",
    "MANGA", "MANGAUSER", "MANGAMETA", "CHAPTER", "CHAPTERUSER", "CHAPTERMETA", "PAGE",
    "CATEGORY", "CATEGORYMETA", "CATEGORYMANGA", "TRACKRECORD", "TRACKSEARCH",
)

fun createDatabase() {
    Files.createDirectories(outDir)
    Files.deleteIfExists(Paths.get("$dbBase.trace.db"))
    Files.deleteIfExists(dbFile)
    val schema = Files.readAllLines(Paths.get("rust/research/h2-final-schema.sql"))
        .filterNot { it == "SCRIPT" }
        .filterNot { it.startsWith("(") }
        .filterNot { it.startsWith("CREATE USER ") }
        .filterNot { it.startsWith("CREATE FORCE TRIGGER ") }
        .joinToString("\n")
    val url = "jdbc:h2:${dbBase.toAbsolutePath().toString().replace('\\', '/')}"
    DriverManager.getConnection(url, "", "").use { c ->
        RunScript.execute(c, StringReader(schema))
        seed(c)
    }
}

fun seed(c: Connection) {
    c.run("INSERT INTO MIGRATIONS(VERSION,NAME,EXECUTED_AT) VALUES (68,'M0068_MoveKoreaderHashToChapter',CURRENT_TIMESTAMP)")
    c.run("INSERT INTO USERACCOUNT(ID,USERNAME,PASSWORD,SESSION_VERSION) VALUES (1,'admin','hash-admin',0)")
    c.run("INSERT INTO USERACCOUNT(ID,USERNAME,PASSWORD,SESSION_VERSION) VALUES (2,'üser😀','hash-two',3)")
    val user3 = c.insert("INSERT INTO USERACCOUNT(USERNAME,PASSWORD) VALUES ('third','hash-three')")
    c.run("INSERT INTO USERROLES(USER_ID,ROLE) VALUES (1,'ADMIN')")
    c.run("INSERT INTO USERROLES(USER_ID,ROLE) VALUES (2,'USER')")
    c.run("INSERT INTO USERROLES(USER_ID,ROLE) VALUES (?,'MANAGER')", user3)
    c.run("INSERT INTO USERPERMISSIONS(USER_ID,PERMISSION) VALUES (2,'MANGA_GET')")
    c.run("INSERT INTO USERPERMISSIONS(USER_ID,PERMISSION) VALUES (?,'SETTINGS_EDIT')", user3)
    c.run("INSERT INTO USERSETTINGS(USER_ID,\"KEY\",\"VALUE\") VALUES (1,'locale','日本語')")
    c.run("INSERT INTO USERSETTINGS(USER_ID,\"KEY\",\"VALUE\") VALUES (2,'unicode','emoji 😀')")
    c.run("INSERT INTO USERSETTINGS(USER_ID,\"KEY\",\"VALUE\") VALUES (2,'empty','')")
    val code1 = c.insert("INSERT INTO USERCODE(USER_ID,\"TYPE\",CODE_HASH,CREATED_BY,CREATED_AT,EXPIRES_AT,CONSUMED_AT,HAS_PERMISSIONS) VALUES (2,'LOGIN','hash-code',1,100,200,NULL,TRUE)")
    c.insert("INSERT INTO USERCODE(USER_ID,\"TYPE\",CODE_HASH,CREATED_BY,CREATED_AT,EXPIRES_AT,CONSUMED_AT,HAS_PERMISSIONS) VALUES (NULL,'TOKEN','hash-token',2,0,0,123,FALSE)")
    c.run("INSERT INTO USERCODEPERMISSIONS(USER_CODE_ID,PERMISSION) VALUES (?,'MANGA_GET')", code1)
    c.insert("INSERT INTO EXTENSIONSTORE(INDEX_URL,NAME,BADGE_LABEL,SIGNING_KEY,CONTACT_WEBSITE,CONTACT_DISCORD,IS_LEGACY,EXTENSION_LIST_URL) VALUES ('https://store.example/index.json','Store 😀','NSFW','signing','https://example','discord',TRUE,'https://list')")
    c.insert("INSERT INTO EXTENSIONSTORE(INDEX_URL,NAME,BADGE_LABEL,SIGNING_KEY,CONTACT_WEBSITE,CONTACT_DISCORD,IS_LEGACY,EXTENSION_LIST_URL) VALUES ('https://store2.example/index.json','Store2','','signing2','',NULL,FALSE,NULL)")
    c.run("INSERT INTO EXTENSION(ID,APK_NAME,NAME,PKG_NAME,VERSION_NAME,VERSION_CODE,LANG,IS_INSTALLED,HAS_UPDATE,IS_OBSOLETE,CLASS_NAME,STORE_INDEX_URL,EXTENSION_LIB,APK_URL,CONTENT_WARNING,JAR_URL) VALUES (1,'localSource','Local Source fake extension','eu.kanade.tachiyomi.source.local','1.2',0,'localsourcelang',TRUE,FALSE,FALSE,'',NULL,'1.2',NULL,0,NULL)")
    val ext2 = c.insert("INSERT INTO EXTENSION(APK_NAME,NAME,PKG_NAME,VERSION_NAME,VERSION_CODE,LANG,IS_INSTALLED,HAS_UPDATE,IS_OBSOLETE,CLASS_NAME,STORE_INDEX_URL,EXTENSION_LIB,APK_URL,CONTENT_WARNING,JAR_URL) VALUES (NULL,'Manga 😀','eu.example.manga','2.0',42,'en',FALSE,TRUE,FALSE,'Clazz','https://store.example/index.json','1.4','https://apk',1,NULL)")
    c.run("INSERT INTO SOURCE(ID,NAME,LANG,EXTENSION,CONTENT_WARNING) VALUES (0,'Local source','localsourcelang',1,0)")
    c.run("INSERT INTO SOURCE(ID,NAME,LANG,EXTENSION,CONTENT_WARNING) VALUES (100,'Mangá 😀','en',?,1)", ext2)
    c.insert("INSERT INTO SOURCEMETA(META_KEY,\"VALUE\",SOURCE_REF,USER_ID) VALUES ('k','v',100,2)")
    c.insert("INSERT INTO SOURCEMETA(META_KEY,\"VALUE\",SOURCE_REF,USER_ID) VALUES ('empty','',100,2)")
    c.insert("INSERT INTO GLOBALMETA(META_KEY,\"VALUE\",USER_ID) VALUES ('g','value 😀',2)")
    c.insert("INSERT INTO GLOBALMETA(META_KEY,\"VALUE\",USER_ID) VALUES ('g2','',?)", user3)
    seedManga(c, user3)
}

fun seedManga(c: Connection, user3: Int) {
    val m1 = c.insert("INSERT INTO MANGA(URL,TITLE,INITIALIZED,ARTIST,AUTHOR,DESCRIPTION,GENRE,STATUS,THUMBNAIL_URL,SOURCE,REAL_URL,LAST_FETCHED_AT,CHAPTERS_LAST_FETCHED_AT,THUMBNAIL_URL_LAST_FETCHED,UPDATE_STRATEGY,MEMO) VALUES ('/m/1','Mangá 😀 日本語',TRUE,NULL,'Author','','Action',1,NULL,100,NULL,123,456,789,'ALWAYS_UPDATE','{\"a\":1}')")
    val m2 = c.insert("INSERT INTO MANGA(URL,TITLE,INITIALIZED,ARTIST,AUTHOR,DESCRIPTION,GENRE,STATUS,THUMBNAIL_URL,SOURCE,REAL_URL,LAST_FETCHED_AT,CHAPTERS_LAST_FETCHED_AT,THUMBNAIL_URL_LAST_FETCHED,UPDATE_STRATEGY,MEMO) VALUES ('/m/2','Second',FALSE,'Artist',NULL,NULL,NULL,0,'https://thumb',0,'https://real',NULL,0,NULL,'NEVER_UPDATE','{}')")
    val m3 = c.insert("INSERT INTO MANGA(URL,TITLE,SOURCE) VALUES ('/m/temp','Temp',0)")
    c.run("DELETE FROM MANGA WHERE ID=?", m3)
    val m4 = c.insert("INSERT INTO MANGA(URL,TITLE,SOURCE) VALUES ('/m/4','Reinserted 😀',0)")
    c.run("INSERT INTO MANGAUSER(MANGA,USER_ID,IN_LIBRARY,IN_LIBRARY_AT,VIEWER,VIEWER_FLAGS,CHAPTER_FLAGS,VERSION,IS_SYNCING,LAST_MODIFIED_AT) VALUES (?,1,TRUE,111,2,NULL,3,4,FALSE,555)", m1)
    c.run("INSERT INTO MANGAUSER(MANGA,USER_ID,IN_LIBRARY,IN_LIBRARY_AT,VIEWER,VIEWER_FLAGS,CHAPTER_FLAGS,VERSION,IS_SYNCING,LAST_MODIFIED_AT) VALUES (?,2,FALSE,0,0,7,0,0,TRUE,0)", m2)
    c.run("INSERT INTO MANGAUSER(MANGA,USER_ID,IN_LIBRARY,IN_LIBRARY_AT,VIEWER,VIEWER_FLAGS,CHAPTER_FLAGS,VERSION,IS_SYNCING,LAST_MODIFIED_AT) VALUES (?,?,TRUE,222,1,NULL,9,10,FALSE,333)", m4, user3)
    c.insert("INSERT INTO MANGAMETA(META_KEY,\"VALUE\",MANGA_REF,USER_ID) VALUES ('meta','😀',?,1)", m1)
    seedChapters(c, m1, m2)
    c.run("INSERT INTO CATEGORY(ID,NAME,IS_DEFAULT,SORT_ORDER,INCLUDE_IN_UPDATE,INCLUDE_IN_DOWNLOAD,VERSION,UID,IS_SYNCING,LAST_MODIFIED_AT,FLAGS,USER_ID,IS_DEFAULT_CATEGORY) VALUES (0,'Default 😀',TRUE,0,-1,-1,2,555,FALSE,777,9,1,TRUE)")
    val cat1 = c.insert("INSERT INTO CATEGORY(NAME,IS_DEFAULT,SORT_ORDER,INCLUDE_IN_UPDATE,INCLUDE_IN_DOWNLOAD,VERSION,UID,IS_SYNCING,LAST_MODIFIED_AT,FLAGS,USER_ID,IS_DEFAULT_CATEGORY) VALUES ('Cat 😀',FALSE,1,NULL,NULL,5,12345,FALSE,999,7,1,FALSE)")
    val cat2 = c.insert("INSERT INTO CATEGORY(NAME,IS_DEFAULT,SORT_ORDER,INCLUDE_IN_UPDATE,INCLUDE_IN_DOWNLOAD,VERSION,UID,IS_SYNCING,LAST_MODIFIED_AT,FLAGS,USER_ID,IS_DEFAULT_CATEGORY) VALUES ('Empty uid',FALSE,2,-1,-1,0,0,FALSE,0,0,2,FALSE)")
    c.insert("INSERT INTO CATEGORYMETA(META_KEY,\"VALUE\",CATEGORY_REF,USER_ID) VALUES ('k','v',?,1)", cat1)
    c.insert("INSERT INTO CATEGORYMETA(META_KEY,\"VALUE\",CATEGORY_REF,USER_ID) VALUES ('n','',NULL,2)")
    c.run("INSERT INTO CATEGORYMANGA(CATEGORY,MANGA,USER_ID) VALUES (?,?,1)", cat1, m1)
    c.run("INSERT INTO CATEGORYMANGA(CATEGORY,MANGA,USER_ID) VALUES (?,?,2)", cat1, m2)
    c.run("INSERT INTO CATEGORYMANGA(CATEGORY,MANGA,USER_ID) VALUES (?,?,?)", cat2, m4, user3)
    c.insert("INSERT INTO TRACKRECORD(MANGA_ID,SYNC_ID,REMOTE_ID,LIBRARY_ID,TITLE,LAST_CHAPTER_READ,TOTAL_CHAPTERS,STATUS,SCORE,REMOTE_URL,START_DATE,FINISH_DATE,\"PRIVATE\",USER_ID) VALUES (?,1,9223372036854775807,NULL,'Track 😀',10.1,50,2,8.5,'https://track',-9223372036854775808,9223372036854775807,TRUE,1)", m1)
    c.insert("INSERT INTO TRACKRECORD(MANGA_ID,SYNC_ID,REMOTE_ID,LIBRARY_ID,TITLE,LAST_CHAPTER_READ,TOTAL_CHAPTERS,STATUS,SCORE,REMOTE_URL,START_DATE,FINISH_DATE,\"PRIVATE\",USER_ID) VALUES (?,2,42,7,'Second track',-0.5,0,0,0.0,'',0,0,FALSE,2)", m2)
    c.insert("INSERT INTO TRACKSEARCH(TRACKER_ID,REMOTE_ID,TITLE,TOTAL_CHAPTERS,TRACKING_URL,COVER_URL,SUMMARY,PUBLISHING_STATUS,PUBLISHING_TYPE,START_DATE,LIBRARY_ID,LAST_CHAPTER_READ,STATUS,SCORE,STARTED_READING_DATE,FINISHED_READING_DATE,\"PRIVATE\",AUTHORS,ARTISTS) VALUES (1,9223372036854775807,'Search 😀',10,'https://t','https://c','Summary','Ongoing','Manga','2020-01-01',NULL,10.1,1,7.5,100,200,TRUE,NULL,NULL)")
    c.insert("INSERT INTO TRACKSEARCH(TRACKER_ID,REMOTE_ID,TITLE,TOTAL_CHAPTERS,TRACKING_URL,COVER_URL,SUMMARY,PUBLISHING_STATUS,PUBLISHING_TYPE,START_DATE,LIBRARY_ID,LAST_CHAPTER_READ,STATUS,SCORE,STARTED_READING_DATE,FINISHED_READING_DATE,\"PRIVATE\",AUTHORS,ARTISTS) VALUES (2,7,'Second search',0,'','','','','','',5,-0.5,0,0.0,0,0,FALSE,'Authors','Artists')")
}

fun seedChapters(c: Connection, m1: Int, m2: Int) {
    val c1 = c.insert("INSERT INTO CHAPTER(URL,NAME,DATE_UPLOAD,CHAPTER_NUMBER,SCANLATOR,SOURCE_ORDER,MANGA,IS_DOWNLOADED,PAGE_COUNT,FETCHED_AT,REAL_URL,MEMO,KOREADER_HASH) VALUES ('/c/1','Chapter 10.1 😀',-1,10.1,NULL,0,?,TRUE,5,999,NULL,'{\"x\":2}','abc')", m1)
    val c2 = c.insert("INSERT INTO CHAPTER(URL,NAME,DATE_UPLOAD,CHAPTER_NUMBER,SCANLATOR,SOURCE_ORDER,MANGA,IS_DOWNLOADED,PAGE_COUNT,FETCHED_AT,REAL_URL,MEMO,KOREADER_HASH) VALUES ('/c/2','Chapter -0.5',9223372036854775807,-0.5,'Scan',1,?,NULL,NULL,0,'https://real','{}',NULL)", m1)
    val c3 = c.insert("INSERT INTO CHAPTER(URL,NAME,SOURCE_ORDER,MANGA) VALUES ('/c/temp','Temp',2,?)", m1)
    c.run("DELETE FROM CHAPTER WHERE ID=?", c3)
    val c4 = c.insert("INSERT INTO CHAPTER(URL,NAME,SOURCE_ORDER,MANGA) VALUES ('/c/4','lone\uD800end',3,?)", m1)
    c.insert("INSERT INTO CHAPTER(URL,NAME,SOURCE_ORDER,MANGA) VALUES ('/c/5','Second manga',0,?)", m2)
    c.run("INSERT INTO CHAPTERUSER(CHAPTER,USER_ID,READ,BOOKMARK,LAST_PAGE_READ,LAST_READ_AT,IS_DOWNLOADED,IS_DOWNLOAD_REQUESTED,VERSION,IS_SYNCING,LAST_MODIFIED_AT) VALUES (?,1,TRUE,FALSE,3,777,TRUE,FALSE,2,FALSE,888)", c1)
    c.run("INSERT INTO CHAPTERUSER(CHAPTER,USER_ID,READ,BOOKMARK,LAST_PAGE_READ,LAST_READ_AT,IS_DOWNLOADED,IS_DOWNLOAD_REQUESTED,VERSION,IS_SYNCING,LAST_MODIFIED_AT) VALUES (?,2,FALSE,TRUE,0,0,FALSE,TRUE,0,FALSE,0)", c2)
    c.run("INSERT INTO CHAPTERUSER(CHAPTER,USER_ID,READ,BOOKMARK,LAST_PAGE_READ,LAST_READ_AT,IS_DOWNLOADED,IS_DOWNLOAD_REQUESTED,VERSION,IS_SYNCING,LAST_MODIFIED_AT) VALUES (?,1,TRUE,TRUE,9,999,TRUE,TRUE,5,TRUE,111)", c4)
    c.insert("INSERT INTO CHAPTERMETA(META_KEY,\"VALUE\",CHAPTER_REF,USER_ID) VALUES ('k','v',?,1)", c4)
    c.insert("INSERT INTO PAGE(\"INDEX\",URL,IMAGE_URL,CHAPTER) VALUES (0,'/p/0',NULL,?)", c1)
    c.insert("INSERT INTO PAGE(\"INDEX\",URL,IMAGE_URL,CHAPTER) VALUES (1,'/p/1','https://img😀',?)", c1)
    c.insert("INSERT INTO PAGE(\"INDEX\",URL,IMAGE_URL,CHAPTER) VALUES (-1,'/p/-1','',?)", c2)
}

fun writeExpected() {
    val url = "jdbc:h2:${dbBase.toAbsolutePath().toString().replace('\\', '/')}"
    DriverManager.getConnection(url, "", "").use { c ->
        val sb = StringBuilder("{\n  \"tables\": {\n")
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
        outDir.resolve("expected.json").toFile().writeText(sb.toString(), Charsets.UTF_8)
    }
}

createDatabase()
writeExpected()
println("wrote $dbFile and expected.json")