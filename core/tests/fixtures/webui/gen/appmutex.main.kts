import android.app.Application
import android.content.SharedPreferences
import com.sun.net.httpserver.HttpServer
import io.javalin.json.JavalinJackson3
import io.javalin.json.JsonMapper
import kotlinx.serialization.json.Json
import org.koin.core.context.startKoin
import org.koin.dsl.module
import suwayomi.tachidesk.server.ApplicationDirs
import suwayomi.tachidesk.server.ServerConfig
import suwayomi.tachidesk.server.util.ConfigTypeRegistration
import xyz.nulldev.ts.config.GlobalConfigManager
import java.io.File
import java.lang.reflect.InvocationHandler
import java.lang.reflect.InvocationTargetException
import java.lang.reflect.Proxy
import java.net.InetSocketAddress
import java.nio.file.Files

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

var body = "{}"
var expectedPath: String? = null
var lastPath = ""

fun main() {
    ConfigTypeRegistration.registerCustomTypes()
    GlobalConfigManager.registerModule(ServerConfig.register { GlobalConfigManager.config })
    val dataRoot = Files.createTempDirectory("suwa-webui-ax-data").toFile().absolutePath
    val tempRoot = Files.createTempDirectory("suwa-webui-ax-temp").toFile().absolutePath
    val appDirs = ApplicationDirs(dataRoot, tempRoot)
    startKoin {
        modules(module {
            single<Application> { FakeApp() }
            single<Json> { Json }
            single<JsonMapper> { JavalinJackson3() }
            single<ApplicationDirs> { appDirs }
        })
    }
    val cfg = GlobalConfigManager.module<ServerConfig>()
    cfg.ip.value = "127.0.0.1"

    val server = HttpServer.create(InetSocketAddress("127.0.0.1", 0), 0)
    server.createContext("/") { exchange ->
        lastPath = exchange.requestURI.path
        val expected = expectedPath
        val bytes = if (expected == null || expected == lastPath) body.toByteArray() else "not found".toByteArray()
        exchange.sendResponseHeaders(if (expected == null || expected == lastPath) 200 else 404, bytes.size.toLong())
        exchange.responseBody.use { it.write(bytes) }
    }
    server.start()
    val port = server.address.port
    cfg.port.value = port

    val out = StringBuilder()
    fun p(s: String) { out.append(s).append('\n') }

    val cls = Class.forName("suwayomi.tachidesk.server.util.AppMutex")
    val inst = cls.getField("INSTANCE").get(null)
    val check = cls.getDeclaredMethod("checkAppMutex").also { it.isAccessible = true }

    val about = "{\"name\":\"Suwayomi-Server\",\"version\":\"v2.4.2512\",\"revision\":\"abc\",\"buildType\":\"stable\",\"buildTime\":1700000000000,\"github\":\"https://github.com/Suwayomi\",\"discord\":\"https://discord.gg\"}"
    val cases = listOf(
        "valid" to about,
        "invalid" to "not json",
        "empty" to "",
        "missing" to "{\"name\":\"x\",\"version\":\"y\",\"buildType\":\"z\",\"buildTime\":1,\"github\":\"g\",\"discord\":\"d\"}",
        "extra" to "{\"name\":\"x\",\"version\":\"y\",\"revision\":\"r\",\"buildType\":\"z\",\"buildTime\":1,\"github\":\"g\",\"discord\":\"d\",\"other\":1}",
        "wrongtype" to "{\"name\":\"x\",\"version\":\"y\",\"revision\":\"r\",\"buildType\":\"z\",\"buildTime\":\"1\",\"github\":\"g\",\"discord\":\"d\"}",
        "overflow" to "{\"name\":\"x\",\"version\":\"y\",\"revision\":\"r\",\"buildType\":\"z\",\"buildTime\":99999999999999999999999,\"github\":\"g\",\"discord\":\"d\"}",
        "array" to "[]",
        "null" to "null",
        "trailing" to about + "x",
        "leading" to " " + about,
        "unicode" to "{\"name\":\"日本語😀\",\"version\":\"y\",\"revision\":\"r\",\"buildType\":\"z\",\"buildTime\":1,\"github\":\"g\",\"discord\":\"d\"}",
    )
    expectedPath = null
    for ((name, b) in cases) {
        body = b
        try {
            val r = check.invoke(inst)
            p("mutex|$name|$r")
        } catch (e: Throwable) {
            val c = (e as? InvocationTargetException)?.targetException ?: e
            p("mutex|$name|THROW ${c.javaClass.simpleName} ${c.message}")
        }
    }

    cfg.webUISubpath.value = "/sub"
    expectedPath = "/sub/api/v1/settings/about/"
    body = about
    try { p("mutex|subpath|" + check.invoke(inst)) }
    catch (e: Throwable) { val c = (e as? InvocationTargetException)?.targetException ?: e; p("mutex|subpath|THROW ${c.javaClass.simpleName}") }
    cfg.webUISubpath.value = ""
    expectedPath = null

    server.stop(0)

    val closed = java.net.ServerSocket(0).use { it.localPort }
    cfg.port.value = closed
    Thread.sleep(50)
    try { p("mutex|closed|" + check.invoke(inst)) }
    catch (e: Throwable) { val c = (e as? InvocationTargetException)?.targetException ?: e; p("mutex|closed|THROW ${c.javaClass.simpleName}") }

    cfg.ip.value = "0.0.0.0"
    cfg.port.value = port
    println("appip|0.0.0.0")
    cfg.ip.value = "127.0.0.1"
    println("appip|127.0.0.1")

    File("rust/core/tests/fixtures/webui/gen/expected-appmutex.txt").writeText(out.toString())
    println(out)
    System.out.flush()
    kotlin.system.exitProcess(0)
}
main()