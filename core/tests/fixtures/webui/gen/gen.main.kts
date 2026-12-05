import android.app.Application
import android.content.SharedPreferences
import eu.kanade.tachiyomi.network.NetworkHelper
import io.javalin.json.JavalinJackson3
import io.javalin.json.JsonMapper
import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.Json
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Protocol
import okhttp3.Response
import okhttp3.ResponseBody.Companion.toResponseBody
import org.koin.core.context.startKoin
import org.koin.dsl.module
import suwayomi.tachidesk.graphql.types.WebUIChannel
import suwayomi.tachidesk.graphql.types.WebUIFlavor
import suwayomi.tachidesk.server.ApplicationDirs
import suwayomi.tachidesk.server.ServerConfig
import suwayomi.tachidesk.server.util.ConfigTypeRegistration
import suwayomi.tachidesk.server.util.ServerSubpath
import xyz.nulldev.ts.config.GlobalConfigManager
import java.io.File
import java.lang.reflect.InvocationHandler
import java.lang.reflect.InvocationTargetException
import java.lang.reflect.Method
import java.lang.reflect.Proxy
import java.nio.file.Files
import java.security.MessageDigest
import kotlin.coroutines.Continuation
import kotlin.coroutines.intrinsics.COROUTINE_SUSPENDED
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException
import kotlin.coroutines.suspendCoroutine

val store = HashMap<String, Any?>()
var editorRef: SharedPreferences.Editor? = null
val editorHandler = InvocationHandler { _, m, args ->
    when (m.name) {
        "putString", "putLong", "putInt", "putBoolean", "putFloat", "putStringSet" -> { store[args[0] as String] = args[1]; editorRef }
        "remove" -> { store.remove(args[0]); editorRef }
        "clear" -> { store.clear(); editorRef }
        "commit" -> true
        "apply" -> null
        else -> null
    }
}
val prefsHandler = InvocationHandler { _, m, args ->
    when (m.name) {
        "getString" -> store[args[0] as String] as String? ?: args[1]
        "getLong" -> store[args[0] as String] as Long? ?: args[1]
        "getInt" -> store[args[0] as String] as Int? ?: args[1]
        "getBoolean" -> store[args[0] as String] as Boolean? ?: args[1]
        "getFloat" -> store[args[0] as String] as Float? ?: args[1]
        "contains" -> store.containsKey(args[0] as String)
        "edit" -> {
            if (editorRef == null) editorRef = Proxy.newProxyInstance(SharedPreferences.Editor::class.java.classLoader, arrayOf(SharedPreferences.Editor::class.java), editorHandler) as SharedPreferences.Editor
            editorRef
        }
        "getAll" -> store.toMap()
        else -> null
    }
}
val prefs = Proxy.newProxyInstance(SharedPreferences::class.java.classLoader, arrayOf(SharedPreferences::class.java), prefsHandler) as SharedPreferences
class FakeApp : Application() {
    override fun getSharedPreferences(name: String?, mode: Int): SharedPreferences = prefs
}

var mappingJson = "[]"
var previewJson = "{\"tag_name\":\"r100\"}"

fun fakeClient(): OkHttpClient = OkHttpClient.Builder().addInterceptor { chain ->
    val url = chain.request().url.toString()
    val body = when {
        url.endsWith("versionToServerVersionMapping.json") -> mappingJson
        url.endsWith("/releases/latest") -> previewJson
        else -> "{}"
    }
    Response.Builder()
        .request(chain.request())
        .protocol(Protocol.HTTP_1_1)
        .code(200)
        .message("OK")
        .body(body.toResponseBody("application/json".toMediaType()))
        .build()
}.build()

fun method(cls: Class<*>, name: String, vararg types: Class<*>): Method {
    val m = cls.getDeclaredMethod(name, *types)
    m.isAccessible = true
    return m
}

suspend fun <T> callSuspend(m: Method, inst: Any?, vararg args: Any?): T = suspendCoroutine { cont ->
    try {
        val r = m.invoke(inst, *(args.toMutableList().apply { add(cont) }.toTypedArray()))
        if (r !== COROUTINE_SUSPENDED) {
            @Suppress("UNCHECKED_CAST")
            cont.resume(r as T)
        }
    } catch (e: InvocationTargetException) {
        cont.resumeWithException(e.targetException)
    }
}

fun <T> runSuspend(m: Method, inst: Any?, vararg args: Any?): T = runBlocking { callSuspend<T>(m, inst, *args) }

fun sync(m: Method, inst: Any?, vararg args: Any?): Any? = m.invoke(inst, *args)

fun hex(bytes: ByteArray): String = bytes.joinToString("") { "%02x".format(it) }
fun md5bytes(bytes: ByteArray): String = hex(MessageDigest.getInstance("MD5").digest(bytes))
fun md5file(file: File): String = md5bytes(file.readBytes())
fun esc(s: String): String {
    val sb = StringBuilder()
    for (c in s) {
        when (c) {
            '\\' -> sb.append("\\\\")
            '\n' -> sb.append("\\n")
            '\r' -> sb.append("\\r")
            '\t' -> sb.append("\\t")
            else -> sb.append(c)
        }
    }
    return sb.toString()
}

fun main() {
    ConfigTypeRegistration.registerCustomTypes()
    GlobalConfigManager.registerModule(ServerConfig.register { GlobalConfigManager.config })
    val helper = NetworkHelper(FakeApp())
    val lazyField = NetworkHelper::class.java.getDeclaredField("client\$delegate")
    lazyField.isAccessible = true
    lazyField.set(helper, lazyOf(fakeClient()))
    val zipPath = File("rust/core/tests/fixtures/webui/webui-fixture.zip").absolutePath
    val dataRoot = Files.createTempDirectory("suwa-webui-data").toFile().absolutePath
    val tempRoot = Files.createTempDirectory("suwa-webui-temp").toFile().absolutePath
    val appDirs = ApplicationDirs(dataRoot, tempRoot)
    startKoin {
        modules(module {
            single<Application> { FakeApp() }
            single { helper }
            single<Json> { Json }
            single<JsonMapper> { JavalinJackson3() }
            single<ApplicationDirs> { appDirs }
        })
    }

    val out = StringBuilder()
    fun p(s: String) { out.append(s).append('\n') }

    val cfg = GlobalConfigManager.module<ServerConfig>()
    val cls = Class.forName("suwayomi.tachidesk.server.util.WebInterfaceManager")
    val inst = cls.getField("INSTANCE").get(null)
    val extract = method(cls, "extractVersion", String::class.java)
    val downloadUrl = method(cls, "getDownloadUrlFor", WebUIFlavor::class.java, String::class.java)
    val localVersion = method(cls, "getLocalVersion", String::class.java)
    val exists = method(cls, "doesLocalWebUIExist", String::class.java)
    val localMd5 = method(cls, "getLocalMD5Sum", String::class.java)
    val extractDownload = method(cls, "extractDownload", String::class.java, String::class.java)
    val createRoot = method(cls, "createServableRoot")
    val latest = method(cls, "getLatestCompatibleVersion", WebUIFlavor::class.java, Continuation::class.java)
    val updateAvailable = method(cls, "isUpdateAvailable", WebUIFlavor::class.java, String::class.java, java.lang.Boolean.TYPE, Continuation::class.java)
    val mappingCache = cls.getDeclaredField("versionMappingCache").also { it.isAccessible = true }.get(inst)
    val previewCache = cls.getDeclaredField("previewVersionCache").also { it.isAccessible = true }.get(inst)
    val invalidateAll = Class.forName("io.github.reactivecircus.cache4k.Cache").getMethod("invalidateAll")
    fun clearCaches() { invalidateAll.invoke(mappingCache); invalidateAll.invoke(previewCache) }

    val build = Class.forName("suwayomi.tachidesk.server.generated.BuildConfig")
    val serverVersion = build.getField("VERSION").get(null) as String
    val bundledTag = build.getField("WEBUI_TAG").get(null) as String
    p("BUILD|$serverVersion|$bundledTag")

    p("FLAVOR")
    for (f in WebUIFlavor.entries) p("flavor|${f.name}|${f.uiName}|${f.repoUrl}|${f.versionMappingUrl}|${f.latestReleaseInfoUrl}|${f.baseFileName}|${f == WebUIFlavor.default}")
    p("default|${WebUIFlavor.default.name}")
    for (v in listOf("WebUI", "VUI", "Custom", "custom", "", "webui", "nope", "日本語")) p("flavorFrom|${esc(v)}|${WebUIFlavor.from(v).name}")
    p("CHANNEL")
    for (v in listOf("BUNDLED", "bundleD", "STABLE", "stable", "PREVIEW", "Preview", "", "x", "日本語")) p("channelFrom|${esc(v)}|${WebUIChannel.from(v).name}")

    p("EXTRACT")
    for (s in listOf("r0", "r1", "r10", "r2147483647", "r-1", "r 1", "1", "", "r", "r2147483648", "r\u0661\u0662", "r٣", "r+1", "r00012", "r😀")) {
        try { p("extract|${esc(s)}|${sync(extract, inst, s)}") }
        catch (e: Throwable) { val c = (e as? InvocationTargetException)?.targetException ?: e; p("extract|${esc(s)}|THROW ${c.javaClass.simpleName}") }
    }

    p("URL")
    for (f in WebUIFlavor.entries) for (v in listOf("r5", "1.2.3", "", "日本語😀", "a/b", "r-1")) p("url|${f.name}|${esc(v)}|${esc(sync(downloadUrl, inst, f, v) as String)}")

    p("LOCAL")
    val versionDir = Files.createTempDirectory("suwa-webui-ver").toFile()
    p("localMissing|${esc(sync(localVersion, inst, versionDir.absolutePath) as String)}")
    p("existsMissing|${sync(exists, inst, versionDir.absolutePath)}")
    val revision = File(versionDir, "revision")
    revision.writeText("  r7 \n")
    p("localTrim|${esc(sync(localVersion, inst, versionDir.absolutePath) as String)}")
    p("existsAfter|${sync(exists, inst, versionDir.absolutePath)}")
    revision.writeText("日本語😀")
    p("localUnicode|${esc(sync(localVersion, inst, versionDir.absolutePath) as String)}")
    val sub = File(versionDir, "nested/revision").also { it.parentFile.mkdirs() }
    p("existsNested|${sync(exists, inst, versionDir.absolutePath)}")

    val md5Dir = Files.createTempDirectory("suwa-webui-md5").toFile()
    fun write(rel: String, bytes: ByteArray) { val f = File(md5Dir, rel); f.parentFile?.mkdirs(); f.writeBytes(bytes) }
    write("a.txt", "hello".toByteArray())
    write("b/c.txt", "日本語😀".toByteArray())
    write("b/empty", ByteArray(0))
    write("z.bin", byteArrayOf(0, -1, 127, -128))
    write("unicodé/😀.txt", "é".toByteArray())
    p("md5|${sync(localMd5, inst, md5Dir.absolutePath)}")
    p("md5Empty|${sync(localMd5, inst, Files.createTempDirectory("suwa-webui-md5-empty").toFile().absolutePath)}")

    p("ZIP")
    val zipTarget = Files.createTempDirectory("suwa-webui-unzip").toFile().resolve("out")
    sync(extractDownload, inst, zipPath, zipTarget.absolutePath)
    val files = zipTarget.walkTopDown().filter { it.isFile }.sortedBy { it.relativeTo(zipTarget).invariantSeparatorsPath }.toList()
    for (f in files) p("zip|${f.relativeTo(zipTarget).invariantSeparatorsPath}|${f.length()}|${md5file(f)}")

    p("SERVABLE")
    fun servableCase(indexHtml: String?, subpath: String): List<String> {
        val root = Files.createTempDirectory("suwa-webui-root").toFile()
        if (indexHtml != null) File(root, "index.html").writeText(indexHtml)
        File(root, "asset.txt").writeText("asset-é")
        File(root, "sub").mkdirs()
        File(root, "sub/x.js").writeText("x()")
        File(appDirs.webUIRoot).deleteRecursively()
        root.copyRecursively(File(appDirs.webUIRoot), overwrite = true)
        cfg.webUISubpath.value = subpath
        return try {
            val served = sync(createRoot, inst) as String
            val index = File(served, "index.html")
            val list = File(served).walkTopDown().filter { it.isFile }.sortedBy { it.relativeTo(File(served)).invariantSeparatorsPath }.map { it.relativeTo(File(served)).invariantSeparatorsPath + "|" + md5file(it) }.toList()
            list + "index|" + if (index.exists()) esc(index.readText()) else "MISSING"
        } catch (e: Throwable) {
            val c = (e as? InvocationTargetException)?.targetException ?: e
            listOf("THROW ${c.javaClass.simpleName} ${c.message}")
        }
    }
    for ((idx, sp) in listOf("<html><head><title>x</title></head></html>" to "", "<html><head><head></head></html>" to "/ui/", null to "ui", "no head here" to "/a/b/")) {
        val r = servableCase(idx, sp)
        p("servable|${idx?.let { esc(it) } ?: "null"}|${esc(sp)}")
        for (line in r) p("servable>|$line")
    }

    p("LATEST")
    val latestCases = listOf(
        Triple(WebUIFlavor.WEBUI, WebUIChannel.BUNDLED, "[]"),
        Triple(WebUIFlavor.WEBUI, WebUIChannel.STABLE, "[{\"uiVersion\":\"r50\",\"serverVersion\":\"r100\"}]"),
        Triple(WebUIFlavor.WEBUI, WebUIChannel.STABLE, "[{\"uiVersion\":\"r3518\",\"serverVersion\":\"r100\"},{\"uiVersion\":\"r3600\",\"serverVersion\":\"r2000\"}]"),
        Triple(WebUIFlavor.WEBUI, WebUIChannel.STABLE, "[{\"uiVersion\":\"r3600\",\"serverVersion\":\"r3000\"}]"),
        Triple(WebUIFlavor.WEBUI, WebUIChannel.STABLE, "[{\"uiVersion\":\"r3600\",\"serverVersion\":\"r2512\"}]"),
        Triple(WebUIFlavor.WEBUI, WebUIChannel.STABLE, "[{\"uiVersion\":\"r3600\",\"serverVersion\":\"r2513\"}]"),
        Triple(WebUIFlavor.VUI, WebUIChannel.STABLE, "[{\"uiVersion\":\"r10\",\"serverVersion\":\"r100\"}]"),
        Triple(WebUIFlavor.WEBUI, WebUIChannel.PREVIEW, "[{\"uiVersion\":\"PREVIEW\",\"serverVersion\":\"r100\"}]"),
        Triple(WebUIFlavor.WEBUI, WebUIChannel.PREVIEW, "[{\"uiVersion\":\"r3600\",\"serverVersion\":\"r100\"}]"),
        Triple(WebUIFlavor.WEBUI, WebUIChannel.STABLE, "[{\"uiVersion\":\"PREVIEW\",\"serverVersion\":\"r100\"},{\"uiVersion\":\"r3518\",\"serverVersion\":\"r100\"}]"),
        Triple(WebUIFlavor.WEBUI, WebUIChannel.STABLE, "[{\"uiVersion\":\"STABLEPREVIEW\",\"serverVersion\":\"r100\"}]"),
        Triple(WebUIFlavor.WEBUI, WebUIChannel.PREVIEW, "[{\"uiVersion\":\"STABLEPREVIEW\",\"serverVersion\":\"r100\"}]"),
        Triple(WebUIFlavor.WEBUI, WebUIChannel.STABLE, "[{\"serverVersion\":\"r100\"}]"),
        Triple(WebUIFlavor.WEBUI, WebUIChannel.STABLE, "[{\"uiVersion\":\"r3518\"}]"),
        Triple(WebUIFlavor.WEBUI, WebUIChannel.STABLE, "[{\"uiVersion\":\"r😀\",\"serverVersion\":\"r100\"}]"),
        Triple(WebUIFlavor.VUI, WebUIChannel.STABLE, "[{\"uiVersion\":\"r😀\",\"serverVersion\":\"r100\"}]"),
        Triple(WebUIFlavor.WEBUI, WebUIChannel.STABLE, "[{\"uiVersion\":\"r3518\",\"serverVersion\":\"r-5\"}]"),
        Triple(WebUIFlavor.WEBUI, WebUIChannel.STABLE, "[{\"uiVersion\":\"r3518\",\"serverVersion\":\"r2147483648\"}]"),
        Triple(WebUIFlavor.WEBUI, WebUIChannel.PREVIEW, "[{\"uiVersion\":\"PREVIEW\",\"serverVersion\":\"r-100\"}]"),
    )
    for ((f, ch, mapping) in latestCases) {
        cfg.webUIChannel.value = ch
        mappingJson = mapping
        previewJson = "{\"tag_name\":\"r9999\"}"
        clearCaches()
        val label = "latest|${f.name}|${ch.name}|${esc(mapping)}"
        try { p("$label|${runSuspend<String>(latest, inst, f)}") }
        catch (e: Throwable) { p("$label|THROW ${e.javaClass.simpleName} ${esc(e.message ?: "")}") }
    }
    cfg.webUIChannel.value = WebUIChannel.PREVIEW
    mappingJson = "[{\"uiVersion\":\"PREVIEW\",\"serverVersion\":\"r100\"}]"
    previewJson = "{\"other\":\"x\"}"
    clearCaches()
    try { p("latest|PREVIEWNONE|${runSuspend<String>(latest, inst, WebUIFlavor.WEBUI)}") }
    catch (e: Throwable) { p("latest|PREVIEWNONE|THROW ${e.javaClass.simpleName} ${esc(e.message ?: "")}") }
    cfg.webUIChannel.value = WebUIChannel.BUNDLED
    mappingJson = "not-json"
    previewJson = "{}"
    clearCaches()
    try { p("latest|BUNDLEDBAD|${runSuspend<String>(latest, inst, WebUIFlavor.WEBUI)}") }
    catch (e: Throwable) { p("latest|BUNDLEDBAD|THROW ${e.javaClass.simpleName} ${esc(e.message ?: "")}") }

    p("UPDATE")
    val updateCases = listOf(
        Triple(WebUIFlavor.WEBUI, "WebUI", "r3518"),
        Triple(WebUIFlavor.WEBUI, "WebUI", "r3517"),
        Triple(WebUIFlavor.WEBUI, "VUI", "r3518"),
        Triple(WebUIFlavor.VUI, "WebUI", "r3600"),
        Triple(WebUIFlavor.VUI, "VUI", "r3600"),
    )
    cfg.webUIChannel.value = WebUIChannel.STABLE
    mappingJson = "[{\"uiVersion\":\"r3518\",\"serverVersion\":\"r100\"},{\"uiVersion\":\"r3600\",\"serverVersion\":\"r2000\"}]"
    previewJson = "{\"tag_name\":\"r9999\"}"
    for ((f, served, current) in updateCases) {
        store["servedWebUIFlavor"] = served
        clearCaches()
        try {
            val r = runSuspend<Pair<String, Boolean>>(updateAvailable, inst, f, current, false)
            p("update|${f.name}|${served}|${current}|${esc(r.first)}|${r.second}")
        } catch (e: Throwable) { p("update|${f.name}|${served}|${current}|THROW ${e.javaClass.simpleName} ${esc(e.message ?: "")}") }
    }
    store["servedWebUIFlavor"] = "WebUI"
    mappingJson = "[]"
    clearCaches()
    for (raise in listOf(false, true)) {
        try {
            val r = runSuspend<Pair<String, Boolean>>(updateAvailable, inst, WebUIFlavor.WEBUI, "r1", raise)
            p("updatefail|$raise|${esc(r.first)}|${r.second}")
        } catch (e: Throwable) { p("updatefail|$raise|THROW ${e.javaClass.simpleName} ${esc(e.message ?: "")}") }
    }

    p("SUB")
    for (v in listOf("", "/", "ui", "/ui/", "  ", "/ /", "a/b", "//x//", "日本語/😀", "\t/\n", "/a/ /")) {
        cfg.webUISubpath.value = v
        p("sub|${esc(v)}|${ServerSubpath.isDefined()}|${esc(ServerSubpath.normalized())}|${esc(ServerSubpath.maybeAddAsPrefix("/api/x"))}|${esc(ServerSubpath.maybeAddAsSuffix("/api/x/"))}|${esc(ServerSubpath.asRootPath())}")
    }

    p("SOCKS")
    val socksCls = Class.forName("suwayomi.tachidesk.server.util.SocksUtilsKt")
    val buildSocks = method(socksCls, "buildSocksProxyUrl")
    val socksCases = listOf(
        listOf(false, 5, "127.0.0.1", "1080"),
        listOf(true, 4, "127.0.0.1", "1080"),
        listOf(true, 5, "127.0.0.1", "1080"),
        listOf(true, 5, "Example.COM", " 8080 "),
        listOf(true, 3, "127.0.0.1", "1080"),
        listOf(true, 5, "127.0.0.1", "0"),
        listOf(true, 5, "127.0.0.1", "65535"),
        listOf(true, 5, "127.0.0.1", "65536"),
        listOf(true, 5, "127.0.0.1", "-1"),
        listOf(true, 5, "127.0.0.1", "+80"),
        listOf(true, 5, "127.0.0.1", "abc"),
        listOf(true, 5, "127.0.0.1", ""),
        listOf(true, 5, "", "1080"),
        listOf(true, 5, "::1", "1080"),
        listOf(true, 5, "[::1]", "1080"),
        listOf(true, 5, "例え.テスト", "1080"),
        listOf(true, 5, "foo bar", "1080"),
        listOf(true, 5, "foo_bar", "1080"),
        listOf(true, 5, "EXAMPLE.com.", "1080"),
    )
    for (c in socksCases) {
        cfg.socksProxyEnabled.value = c[0] as Boolean
        cfg.socksProxyVersion.value = c[1] as Int
        cfg.socksProxyHost.value = c[2] as String
        cfg.socksProxyPort.value = c[3] as String
        try {
            val r = sync(buildSocks, null)
            p("socks|${c.joinToString("|") { esc(it.toString()) }}|${if (r == null) "null" else esc(r.toString())}")
        } catch (e: Throwable) {
            val cause = (e as? InvocationTargetException)?.targetException ?: e
            p("socks|${c.joinToString("|") { esc(it.toString()) }}|THROW ${cause.javaClass.simpleName} ${esc(cause.message ?: "")}")
        }
    }

    File("rust/core/tests/fixtures/webui/gen/expected.txt").writeText(out.toString())
    println(out)
    System.out.flush()
    kotlin.system.exitProcess(0)
}
main()