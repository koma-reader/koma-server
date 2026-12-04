import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonArray
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import suwayomi.tachidesk.manga.impl.extension.github.NetworkExtensionStore
import suwayomi.tachidesk.manga.impl.extension.github.NetworkLegacyExtension
import suwayomi.tachidesk.manga.impl.extension.github.NetworkLegacyExtensionRepo
import suwayomi.tachidesk.manga.impl.extension.github.toExtensionInfo
import suwayomi.tachidesk.manga.impl.extension.github.toExtensionInfos
import suwayomi.tachidesk.manga.model.dataclass.ExtensionInfo
import suwayomi.tachidesk.manga.model.dataclass.ExtensionStore

val json = Json {
    ignoreUnknownKeys = true
    explicitNulls = false
}

fun read(name: String): String =
    java.io.File("rust/core/tests/fixtures/extension/inputs/$name").readText()



fun ExtensionStore.toJson(): JsonObject =
    buildJsonObject {
        put("indexUrl", indexUrl)
        put("name", name)
        put("badgeLabel", badgeLabel)
        put("signingKey", signingKey)
        put("website", contact.website)
        put("discord", contact.discord)
        put("isLegacy", isLegacy)
        put("extensionListUrl", extensionListUrl)
    }

fun ExtensionInfo.toJson(): JsonObject =
    buildJsonObject {
        put("storeIndexUrl", storeIndexUrl)
        put("name", name)
        put("pkgName", pkgName)
        put("apkUrl", apkUrl)
        put("jarUrl", jarUrl)
        put("iconUrl", iconUrl)
        put("extensionLib", extensionLib)
        put("versionCode", versionCode)
        put("versionName", versionName)
        put("lang", lang)
        put("contentWarning", contentWarning.name)
        put(
            "sources",
            buildJsonArray {
                sources.forEach { source ->
                    add(
                        buildJsonObject {
                            put("id", source.id)
                            put("name", source.name)
                            put("lang", source.lang)
                            put("homeUrl", source.homeUrl)
                            put("message", source.message)
                            put("contentWarning", source.contentWarning.name)
                        },
                    )
                }
            },
        )
    }

val indexUrl = "https://example.test/index.min.json"

val basicStore = json.decodeFromString<NetworkExtensionStore>(read("store_basic.json"))
val basicDomain = basicStore.toExtensionStore(indexUrl)
val basicExtensions = basicStore.extensionList!!.toExtensionInfos(basicDomain)

val noListStore = json.decodeFromString<NetworkExtensionStore>(read("store_no_list.json"))
val noListDomain = noListStore.toExtensionStore(indexUrl)

val repoPlain = json.decodeFromString<NetworkLegacyExtensionRepo>(read("repo_plain.json"))
val repoPlainDomain = repoPlain.toExtensionStore("https://legacy.test/repo.json")
val legacyExtensions = json.decodeFromString<List<NetworkLegacyExtension>>(read("legacy_index.json"))
val legacyBase = "https://legacy.test"
val legacyInfos = legacyExtensions.map { it.toExtensionInfo(repoPlainDomain, legacyBase) }

val repoShort = json.decodeFromString<NetworkLegacyExtensionRepo>(read("repo_short.json"))
val repoShortDomain = repoShort.toExtensionStore("https://old.test/repo.json")

val urlVariants =
    listOf(
        "https://a.test/index.min.json",
        "https://a.test/index.min.json/",
        "https://a.test/x/index.min.json?y=1",
        "index.min.json",
        "https://a.test/repo.json",
        "https://a.test/index.min.json/index.min.json",
        "",
    ).map { url ->
        buildJsonObject {
            put("input", url)
            put("endsWith", url.endsWith("/index.min.json"))
            put("replacement", url.replace("/index.min.json", "/repo.json"))
            put("removeSuffix", url.removeSuffix("/repo.json"))
        }
    }

val legacyUrlVariants =
    listOf("https://a.test/repo.json", "repo.json", "https://a.test/x", "https://a.test/repo.json/repo.json", "")
        .map { url ->
            buildJsonObject {
                put("input", url)
                put("removeSuffix", url.removeSuffix("/repo.json"))
            }
        }

data class DecodeCase(
    val name: String,
    val decode: (String) -> Any?,
)

val decodeCases =
    listOf(
        DecodeCase("store_missing_contact") { json.decodeFromString<NetworkExtensionStore>(it) },
        DecodeCase("store_missing_discord") { json.decodeFromString<NetworkExtensionStore>(it) },
        DecodeCase("store_missing_extension_list") { json.decodeFromString<NetworkExtensionStore>(it) },
        DecodeCase("store_missing_extension_list_url") { json.decodeFromString<NetworkExtensionStore>(it) },
        DecodeCase("store_null_contact") { json.decodeFromString<NetworkExtensionStore>(it) },
        DecodeCase("store_null_name") { json.decodeFromString<NetworkExtensionStore>(it) },
        DecodeCase("store_numeric_warning") { json.decodeFromString<NetworkExtensionStore>(it) },
        DecodeCase("store_unknown_warning") { json.decodeFromString<NetworkExtensionStore>(it) },
        DecodeCase("store_missing_warning") { json.decodeFromString<NetworkExtensionStore>(it) },
        DecodeCase("store_float_version") { json.decodeFromString<NetworkExtensionStore>(it) },
        DecodeCase("store_string_version") { json.decodeFromString<NetworkExtensionStore>(it) },
        DecodeCase("store_top_array") { json.decodeFromString<NetworkExtensionStore>(it) },
        DecodeCase("store_empty_object") { json.decodeFromString<NetworkExtensionStore>(it) },
        DecodeCase("store_empty_string") { json.decodeFromString<NetworkExtensionStore>(it) },
        DecodeCase("store_trailing_garbage") { json.decodeFromString<NetworkExtensionStore>(it) },
        DecodeCase("store_duplicate_keys") { json.decodeFromString<NetworkExtensionStore>(it) },
        DecodeCase("store_unknown_extension_key") { json.decodeFromString<NetworkExtensionStore>(it) },
        DecodeCase("store_missing_resources") { json.decodeFromString<NetworkExtensionStore>(it) },
        DecodeCase("store_sources_null") { json.decodeFromString<NetworkExtensionStore>(it) },
        DecodeCase("store_source_missing_language") { json.decodeFromString<NetworkExtensionStore>(it) },
        DecodeCase("list_missing_extensions") { json.decodeFromString<NetworkExtensionStore.ExtensionList>(it) },
        DecodeCase("list_null_extensions") { json.decodeFromString<NetworkExtensionStore.ExtensionList>(it) },
        DecodeCase("repo_missing_index_v2") { json.decodeFromString<NetworkLegacyExtensionRepo>(it) },
        DecodeCase("repo_missing_short_name") { json.decodeFromString<NetworkLegacyExtensionRepo>(it) },
        DecodeCase("repo_null_name") { json.decodeFromString<NetworkLegacyExtensionRepo>(it) },
        DecodeCase("legacy_missing_sources") { json.decodeFromString<List<NetworkLegacyExtension>>(it) },
        DecodeCase("legacy_missing_nsfw") { json.decodeFromString<List<NetworkLegacyExtension>>(it) },
        DecodeCase("legacy_float_code") { json.decodeFromString<List<NetworkLegacyExtension>>(it) },
        DecodeCase("legacy_extra_keys") { json.decodeFromString<List<NetworkLegacyExtension>>(it) },
        DecodeCase("legacy_empty_array") { json.decodeFromString<List<NetworkLegacyExtension>>(it) },
    )

val storeBase =
    """{"name":"n","badgeLabel":"b","signingKey":"s","contact":{"website":"w","discord":null},"extensionList":null,"extensionListUrl":null}"""

val extensionBase =
    """"name":"e","packageName":"p","resources":{"apkUrl":"a","iconUrl":"i"},"extensionLib":"1","versionCode":1,"versionName":"1","contentWarning":"SAFE","sources":[]"""

val decodeInputs =
    mapOf(
        "store_missing_contact" to """{"name":"n","badgeLabel":"b","signingKey":"s","extensionList":null,"extensionListUrl":null}""",
        "store_missing_discord" to """{"name":"n","badgeLabel":"b","signingKey":"s","contact":{"website":"w"},"extensionList":null,"extensionListUrl":null}""",
        "store_missing_extension_list" to """{"name":"n","badgeLabel":"b","signingKey":"s","contact":{"website":"w","discord":null},"extensionListUrl":null}""",
        "store_missing_extension_list_url" to """{"name":"n","badgeLabel":"b","signingKey":"s","contact":{"website":"w","discord":null},"extensionList":null}""",
        "store_null_contact" to """{"name":"n","badgeLabel":"b","signingKey":"s","contact":null,"extensionList":null,"extensionListUrl":null}""",
        "store_null_name" to """{"name":null,"badgeLabel":"b","signingKey":"s","contact":{"website":"w","discord":null},"extensionList":null,"extensionListUrl":null}""",
        "store_numeric_warning" to """{"name":"n","badgeLabel":"b","signingKey":"s","contact":{"website":"w","discord":null},"extensionListUrl":null,"extensionList":{"extensions":[{${extensionBase.replace("\"contentWarning\":\"SAFE\"", "\"contentWarning\":1")}}]}}""",
        "store_unknown_warning" to """{"name":"n","badgeLabel":"b","signingKey":"s","contact":{"website":"w","discord":null},"extensionListUrl":null,"extensionList":{"extensions":[{${extensionBase.replace("\"contentWarning\":\"SAFE\"", "\"contentWarning\":\"WHAT\"")}}]}}""",
        "store_missing_warning" to """{"name":"n","badgeLabel":"b","signingKey":"s","contact":{"website":"w","discord":null},"extensionListUrl":null,"extensionList":{"extensions":[{${extensionBase.replace(",\"contentWarning\":\"SAFE\"", "")}}]}}""",
        "store_float_version" to """{"name":"n","badgeLabel":"b","signingKey":"s","contact":{"website":"w","discord":null},"extensionListUrl":null,"extensionList":{"extensions":[{${extensionBase.replace("\"versionCode\":1", "\"versionCode\":1.5")}}]}}""",
        "store_string_version" to """{"name":"n","badgeLabel":"b","signingKey":"s","contact":{"website":"w","discord":null},"extensionListUrl":null,"extensionList":{"extensions":[{${extensionBase.replace("\"versionCode\":1", "\"versionCode\":\"1\"")}}]}}""",
        "store_top_array" to "[]",
        "store_empty_object" to "{}",
        "store_empty_string" to "",
        "store_trailing_garbage" to "$storeBase x",
        "store_duplicate_keys" to """{"name":"first","name":"second","badgeLabel":"b","signingKey":"s","contact":{"website":"w","discord":null},"extensionList":null,"extensionListUrl":null}""",
        "store_unknown_extension_key" to """{"name":"n","badgeLabel":"b","signingKey":"s","contact":{"website":"w","discord":null},"extensionListUrl":null,"extensionList":{"extensions":[{${extensionBase},"extra":{"a":1}}]}}""",
        "store_missing_resources" to """{"name":"n","badgeLabel":"b","signingKey":"s","contact":{"website":"w","discord":null},"extensionListUrl":null,"extensionList":{"extensions":[{"name":"e","packageName":"p","extensionLib":"1","versionCode":1,"versionName":"1","contentWarning":"SAFE","sources":[]}]}}""",
        "store_sources_null" to """{"name":"n","badgeLabel":"b","signingKey":"s","contact":{"website":"w","discord":null},"extensionListUrl":null,"extensionList":{"extensions":[{${extensionBase.replace("\"sources\":[]", "\"sources\":null")}}]}}""",
        "store_source_missing_language" to """{"name":"n","badgeLabel":"b","signingKey":"s","contact":{"website":"w","discord":null},"extensionListUrl":null,"extensionList":{"extensions":[{${extensionBase.replace("\"sources\":[]", "\"sources\":[{\"id\":1,\"name\":\"x\"}]")}}]}}""",
        "list_missing_extensions" to "{}",
        "list_null_extensions" to """{"extensions":null}""",
        "repo_missing_index_v2" to """{"meta":{"name":"n","shortName":null,"website":"w","signingKeyFingerprint":"k"}}""",
        "repo_missing_short_name" to """{"index_v2":null,"meta":{"name":"n","website":"w","signingKeyFingerprint":"k"}}""",
        "repo_null_name" to """{"index_v2":null,"meta":{"name":null,"shortName":null,"website":"w","signingKeyFingerprint":"k"}}""",
        "legacy_missing_sources" to """[{"name":"n","pkg":"p","apk":"a","lang":"l","version":"1","code":1,"nsfw":0}]""",
        "legacy_missing_nsfw" to """[{"name":"n","pkg":"p","apk":"a","lang":"l","version":"1","code":1}]""",
        "legacy_float_code" to """[{"name":"n","pkg":"p","apk":"a","lang":"l","version":"1","code":1.5,"nsfw":0}]""",
        "legacy_extra_keys" to """[{"name":"n","pkg":"p","apk":"a","lang":"l","version":"1","code":1,"nsfw":0,"extra":true}]""",
        "legacy_empty_array" to "[]",
    )

val decodeResults =
    buildJsonObject {
        decodeCases.forEach { case ->
            val result =
                runCatching { case.decode(decodeInputs.getValue(case.name)) }
            put(
                case.name,
                buildJsonObject {
                    put("ok", result.isSuccess)
                    if (result.isFailure) {
                        put("error", result.exceptionOrNull()!!::class.simpleName)
                    }
                },
            )
        }
    }

fun decodeExtension(extension: String): NetworkExtensionStore.Extension =
    json
        .decodeFromString<NetworkExtensionStore>(
            """{"name":"n","badgeLabel":"b","signingKey":"s","contact":{"website":"w","discord":null},"extensionList":{"extensions":[$extension]}}""",
        ).extensionList!!
        .extensions[0]

fun extensionJson(
    versionCode: String,
    contentWarning: String = "\"SAFE\"",
): String =
    """{"name":"e","packageName":"p","resources":{"apkUrl":"a","iconUrl":"i"},"extensionLib":"1","versionCode":$versionCode,"versionName":"1","contentWarning":$contentWarning,"sources":[]}"""

val numericInputs =
    mapOf(
        "plain" to "1",
        "negative" to "-1",
        "quoted" to "\"1\"",
        "quoted_negative" to "\"-1\"",
        "quoted_plus" to "\"+1\"",
        "quoted_space" to "\" 1\"",
        "quoted_float" to "\"1.5\"",
        "quoted_exponent" to "\"1e3\"",
        "float" to "1.5",
        "float_zero" to "1.0",
        "exponent" to "1e3",
        "true" to "true",
        "null" to "null",
        "hex" to "\"0x10\"",
        "arabic_digits" to "\"\\u0661\\u0662\"",
        "max" to "9223372036854775807",
        "overflow" to "9223372036854775808",
        "min" to "-9223372036854775808",
        "underflow" to "-9223372036854775809",
        "quoted_E" to "\"1E3\"",
        "quoted_neg_exponent" to "\"-1e3\"",
        "quoted_frac_exponent" to "\"1.0e3\"",
        "quoted_exp_negative" to "\"1e-3\"",
        "quoted_exp_bare" to "\"1e\"",
        "quoted_e_only" to "\"e3\"",
        "quoted_exp_divisible" to "\"1000e-3\"",
        "quoted_exp_ten" to "\"10e-1\"",
        "quoted_exp_hundred" to "\"100e-2\"",
        "quoted_zero_exp" to "\"0e-3\"",
        "quoted_underscore" to "\"1_000\"",
        "quoted_empty" to "\"\"",
        "quoted_minus" to "\"-\"",
        "quoted_leading_zero" to "\"01\"",
        "quoted_minus_zero" to "\"-0\"",
        "quoted_trailing_space" to "\"1 \"",
        "number_E" to "1E3",
        "number_neg_exponent" to "1e-3",
        "number_leading_zero" to "01",
        "number_minus_zero" to "-0",
        "number_negative_zero_float" to "-0.0",
        "number_three_decimals" to "1.000",
        "number_exp_fraction" to "0.1e1",
        "number_huge_exp" to "1e400",
    )

val numericVariants =
    buildJsonObject {
        numericInputs.forEach { (name, value) ->
            val result = runCatching { decodeExtension(extensionJson(value)).versionCode.toString() }
            put(
                name,
                buildJsonObject {
                    if (result.isSuccess) {
                        put("ok", true)
                        put("value", result.getOrThrow())
                    } else {
                        put("ok", false)
                    }
                },
            )
        }
    }

val warningInputs =
    listOf(
        "CONTENT_WARNING_UNSPECIFIED",
        "CONTENT_WARNING_SAFE",
        "CONTENT_WARNING_MIXED",
        "CONTENT_WARNING_NSFW",
        "UNSPECIFIED",
        "SAFE",
        "MIXED",
        "NSFW",
        "safe",
    )

val warningVariants =
    buildJsonObject {
        warningInputs.forEach { name ->
            val result =
                runCatching {
                    val extension = decodeExtension(extensionJson("1", "\"$name\""))
                    NetworkExtensionStore.ExtensionList(listOf(extension))
                        .toExtensionInfos(basicDomain)[0]
                        .contentWarning
                        .name
                }
            put(
                name,
                buildJsonObject {
                    if (result.isSuccess) {
                        put("ok", true)
                        put("value", result.getOrThrow())
                    } else {
                        put("ok", false)
                    }
                },
            )
        }
    }

val legacyNumericVariants =
    buildJsonObject {
        listOf("0", "\"0\"", "1", "\"1\"", "2", "-1", "1.0", "\"1.5\"", "true").forEach { nsfw ->
            val text =
                """[{"name":"n","pkg":"p","apk":"a","lang":"l","version":"1","code":$nsfw,"nsfw":$nsfw}]"""
            val result = runCatching { json.decodeFromString<List<NetworkLegacyExtension>>(text)[0].nsfw.toString() }
            put(
                nsfw,
                buildJsonObject {
                    if (result.isSuccess) {
                        put("ok", true)
                        put("value", result.getOrThrow())
                    } else {
                        put("ok", false)
                    }
                },
            )
        }
    }

val fallbackProbe =
    buildJsonObject {
        val attempts =
            mapOf(
                "store_as_repo" to { json.decodeFromString<NetworkLegacyExtensionRepo>(storeBase) },
                "repo_as_store" to { json.decodeFromString<NetworkExtensionStore>(read("repo_plain.json")) },
                "storebasic_as_repo" to { json.decodeFromString<NetworkLegacyExtensionRepo>(read("store_basic.json")) },
            )
        attempts.forEach { (name, attempt) ->
            val error = runCatching { attempt() }.exceptionOrNull()
            put(
                name,
                buildJsonObject {
                    put("ok", error == null)
                    if (error != null) {
                        put("error", error::class.simpleName)
                        put("illegal_argument", error is IllegalArgumentException)
                    }
                },
            )
        }
    }

val truncationInputs =
    listOf(
        0L,
        1L,
        -1L,
        2_147_483_647L,
        2_147_483_648L,
        4_294_967_295L,
        4_294_967_296L,
        -2_147_483_649L,
        9_223_372_036_854_775_807L,
        Long.MIN_VALUE,
    )

val truncationResults =
    buildJsonArray {
        truncationInputs.forEach { add(buildJsonObject { put("input", it); put("int", it.toInt()) }) }
    }

val maxByTie = listOf("first", "second", "third").maxBy { 5 }

val expected =
    buildJsonObject {
        put(
            "store_basic",
            buildJsonObject {
                put("store", basicDomain.toJson())
                put("extensions", buildJsonArray { basicExtensions.forEach { add(it.toJson()) } })
            },
        )
        put("store_no_list", buildJsonObject { put("store", noListDomain.toJson()) })
        put(
            "legacy_index",
            buildJsonObject {
                put("store", repoPlainDomain.toJson())
                put("baseUrl", legacyBase)
                put("extensions", buildJsonArray { legacyInfos.forEach { add(it.toJson()) } })
            },
        )
        put("repo_plain", buildJsonObject { put("store", repoPlainDomain.toJson()) })
        put("repo_short", buildJsonObject { put("store", repoShortDomain.toJson()) })
        put("url_variants", buildJsonArray { urlVariants.forEach { add(it) } })
        put("legacy_url_variants", buildJsonArray { legacyUrlVariants.forEach { add(it) } })
        put("decode_results", decodeResults)
        put(
            "decode_inputs",
            buildJsonObject { decodeInputs.forEach { (name, text) -> put(name, text) } },
        )
        put("numeric_variants", numericVariants)
        put(
            "numeric_inputs",
            buildJsonObject { numericInputs.forEach { (name, token) -> put(name, token) } },
        )
        put("warning_variants", warningVariants)
        put("legacy_numeric_variants", legacyNumericVariants)
        put("fallback_probe", fallbackProbe)
        put("truncation", truncationResults)
        put("max_by_tie", maxByTie)
    }

java.io.File("rust/core/tests/fixtures/extension/gen/expected.json").writeText(expected.toString(), Charsets.UTF_8)