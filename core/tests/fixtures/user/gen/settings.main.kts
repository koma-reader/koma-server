import com.typesafe.config.ConfigFactory
import com.typesafe.config.ConfigRenderOptions
import io.github.config4k.ClassContainer
import io.github.config4k.readers.SelectReader
import io.github.config4k.toConfig
import org.jetbrains.exposed.v1.core.SortOrder
import suwayomi.tachidesk.graphql.types.DownloadConversion
import suwayomi.tachidesk.server.util.ConfigTypeRegistration
import java.io.File
import kotlin.reflect.KClass
import kotlin.reflect.typeOf
import kotlin.time.Duration
import kotlin.time.Duration.Companion.hours
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.minutes
import kotlin.time.Duration.Companion.seconds

ConfigTypeRegistration.registerCustomTypes()

val out = File("rust/core/tests/fixtures/user/gen/out")
out.mkdirs()

fun hex(text: String): String = text.toByteArray(Charsets.UTF_8).joinToString("") { "%02x".format(it.toInt() and 0xff) }

fun enc(value: Any): String =
    when (value) {
        is Boolean -> value.toString()
        is Int -> value.toString()
        is Double -> value.toString()
        is Enum<*> -> value.name
        else -> value.toConfig("internal").getValue("internal").render()
    }

inline fun <reified T : Any> dec(raw: String): T {
    val t = T::class
    return when (t) {
        Boolean::class -> raw.toBoolean() as T
        Int::class -> raw.toInt() as T
        Double::class -> raw.toDouble() as T
        else -> {
            if (t.java.isEnum) {
                t.java.enumConstants.first { (it as Enum<*>).name == raw } as T
            } else {
                val config = ConfigFactory.parseString("internal=$raw")
                val kType = typeOf<T>()
                val args =
                    T::class.typeParameters.mapIndexed { index, parameter ->
                        parameter.name to ClassContainer(kType.arguments[index].type!!.classifier as KClass<*>)
                    }.toMap()
                val reader = SelectReader.getReader(ClassContainer(t, args))
                reader(config, "internal") as T
            }
        }
    }
}

fun canonicalDuration(value: Duration): String = value.toString()

fun canonicalConversions(value: Map<String, DownloadConversion>): String =
    value.entries
        .sortedBy { it.key }
        .joinToString(";") { (mime, conversion) ->
            val headers =
                conversion.headers
                    ?.toSortedMap()
                    ?.entries
                    ?.joinToString(",") { "${it.key}=${it.value}" }
                    ?: "null"
            listOf(
                mime,
                conversion.target,
                conversion.compressionLevel?.toString() ?: "null",
                conversion.callTimeout?.toString() ?: "null",
                conversion.connectTimeout?.toString() ?: "null",
                headers,
            ).joinToString(">")
        }

val two =
    mapOf(
        "image/webp" to
            DownloadConversion(
                target = "image/jpeg",
                compressionLevel = 0.8,
                callTimeout = 5.seconds,
                connectTimeout = 10.seconds,
                headers = mapOf("X-Test" to "value", "X-Ünicode" to "välue 😀"),
            ),
        "imagé/png" to DownloadConversion(target = "image/webp"),
    )

val encoded = linkedMapOf<String, String>()
encoded["string-host"] = enc("https://sync.example.com")
encoded["string-empty"] = enc("")
encoded["string-unicode"] = enc("pässwörd 😀 \"quoted\" \\slash\nline")
encoded["duration-12h"] = enc(12.hours)
encoded["duration-0"] = enc(0.seconds)
encoded["duration-mixed"] = enc(1.hours + 30.minutes)
encoded["duration-frac"] = enc(1500.milliseconds)
encoded["duration-neg"] = enc((-5).seconds)
encoded["double-08"] = enc(0.8)
encoded["double-tiny"] = enc(0.000000000000001)
encoded["double-negzero"] = enc(-0.0)
encoded["double-big"] = enc(1e300)
encoded["enum-asc"] = enc(SortOrder.ASC)
encoded["enum-desc"] = enc(SortOrder.DESC)
encoded["map-empty"] = enc(emptyMap<String, DownloadConversion>())
encoded["map-two"] = enc(two)
encoded["map-min"] = enc(mapOf("image/gif" to DownloadConversion(target = "image/png")))

val encodeLines = encoded.entries.map { (name, value) -> "$name|${hex(value)}" }
File(out, "settings-encode.txt").writeText(encodeLines.joinToString("\n", postfix = "\n"), Charsets.UTF_8)

val canonical = linkedMapOf<String, String>()
canonical["string-host"] = dec<String>(encoded.getValue("string-host"))
canonical["string-empty"] = dec<String>(encoded.getValue("string-empty"))
canonical["string-unicode"] = dec<String>(encoded.getValue("string-unicode"))
canonical["duration-12h"] = canonicalDuration(dec(encoded.getValue("duration-12h")))
canonical["duration-0"] = canonicalDuration(dec(encoded.getValue("duration-0")))
canonical["duration-mixed"] = canonicalDuration(dec(encoded.getValue("duration-mixed")))
canonical["duration-frac"] = canonicalDuration(dec(encoded.getValue("duration-frac")))
canonical["duration-neg"] = canonicalDuration(dec(encoded.getValue("duration-neg")))
canonical["double-08"] = dec<Double>(encoded.getValue("double-08")).toString()
canonical["double-tiny"] = dec<Double>(encoded.getValue("double-tiny")).toString()
canonical["double-negzero"] = dec<Double>(encoded.getValue("double-negzero")).toString()
canonical["double-big"] = dec<Double>(encoded.getValue("double-big")).toString()
canonical["enum-asc"] = dec<SortOrder>(encoded.getValue("enum-asc")).name
canonical["enum-desc"] = dec<SortOrder>(encoded.getValue("enum-desc")).name
canonical["map-empty"] = canonicalConversions(dec(encoded.getValue("map-empty")))
canonical["map-two"] = canonicalConversions(dec(encoded.getValue("map-two")))
canonical["map-min"] = canonicalConversions(dec(encoded.getValue("map-min")))

val decodeLines = canonical.entries.map { (name, value) -> "$name|${hex(value)}" }
File(out, "settings-decode.txt").writeText(decodeLines.joinToString("\n", postfix = "\n"), Charsets.UTF_8)

val conversions = mapOf("image/webp" to DownloadConversion(target = "image/jpeg", headers = mapOf("X-Test" to "value")))
val entries =
    linkedMapOf(
        "excludeUnreadChapters" to enc(false),
        "opdsItemsPerPage" to enc(250),
        "opdsChapterSortOrder" to enc(SortOrder.ASC),
        "syncInterval" to enc(12.hours),
        "syncYomiHost" to enc("https://sync.example.com/ünicode 😀"),
        "serveConversions" to enc(conversions),
        "syncYomiApiKey" to enc(""),
    )
val rendered = ConfigFactory.parseMap(entries).root().render(ConfigRenderOptions.concise().setJson(true))
File(out, "backfill.json").writeText(rendered, Charsets.UTF_8)

println("wrote settings fixtures")