import graphql.GraphQLContext
import graphql.execution.CoercedVariables
import graphql.language.IntValue
import graphql.language.StringValue
import java.io.File
import java.util.Locale
import kotlin.time.Duration
import org.jetbrains.exposed.v1.core.SortOrder
import suwayomi.tachidesk.graphql.server.primitives.Cursor
import suwayomi.tachidesk.graphql.server.primitives.GraphQLCursor
import suwayomi.tachidesk.graphql.server.primitives.GraphQLDurationAsString
import suwayomi.tachidesk.graphql.server.primitives.GraphQLLongAsString
import suwayomi.tachidesk.graphql.server.primitives.GraphQLUpload
import suwayomi.tachidesk.graphql.server.primitives.maybeSwap
import suwayomi.tachidesk.graphql.server.primitives.reversed

val ctx: GraphQLContext = GraphQLContext.newContext().build()
val lines = mutableListOf<String>()

fun check(kind: String, input: String, block: () -> Any?) {
    try {
        lines.add(listOf(kind, input, "OK", block().toString()).joinToString("|"))
    } catch (e: Throwable) {
        lines.add(listOf(kind, input, "ERR", e::class.simpleName.toString()).joinToString("|"))
    }
}

fun check2(kind: String, input: String, block: () -> Pair<Any?, Any?>) {
    try {
        val (a, b) = block()
        lines.add(listOf(kind, input, "OK", a.toString(), b.toString()).joinToString("|"))
    } catch (e: Throwable) {
        lines.add(listOf(kind, input, "ERR", e::class.simpleName.toString()).joinToString("|"))
    }
}

val durationInputs = listOf(
    "PT0S", "PS", "PT1S", "PT90M", "PT1H30M", "P1D", "P2DT3H4M5S",
    "PT0.5S", "PT0.001S", "PT0.000001S", "PT0.000000001S", "PT0.123456789S",
    "PT1.5S", "PT1.1234567891S", "PT-1S", "-PT1S", "-P1DT2H", "PT1M30.5S",
    "P1W", "P1Y", "P1M", "PT", "P", "", "  PT1S", "PT1S ", "pt1s",
    "P0001D", "PT01H", "PT+1H", "P1DT", "PT1H2M3S4", "PT9223372036854775807S",
    "P0D", "PT0M", "P1DT0S", "PT1.000S", "PT1.100S", "PT1.120S",
    "Infinity", "-Infinity", "+Infinity", "infinity", "10s", "1h 30m", "-(1h 30m)",
    "(1h 30m)", "-1h 30m", "+1h 30m", "1h -30m", "1d 12h", "1.5s", ".5s", "1h30m",
    "PT1H-30M", "P-1DT-2H", "PT1.5H", "PT0.0000000009S", "PT0.9999999999S",
    "P9223372036854775807D", "P53368D", "P53367D", "P53368DT1S", "P-53368D",
    "PT1500m", "PT90.5M", "PT0.0000000001S", "PT1S1S", "PT1M1H", "PT-0.5S",
    "1ns", "1us", "1ms", "1m", "1h", "1d", "1d 12h 30m 15.5s", "1h 0m 30.340s",
    "500us", "24ns", "1d2h", "1m1h",
    "PT++1H", "PT+-1H", "PT--1S", "PT+0.5S", "PT-1.5S",
    "1.5h", "1.5ms", "1.5d", "0.5us", "1s1ms", "1s1us", "1s1ns",
    "1.1234567890123456s", "1.1234567890123456h", "PT0.123456789012345678S",
    "9223372036854775807ns", "9223372036854775808ns", "1.5m", "-1.5h", "-(1.5h)",
    "1000000us", "999999us", "1234567us", "1234567ns", "0.0000000015s",
    "0.0000000025s", "0.0000000005s", "1.0000000005s", "1.999999999999999999h",
    "4611686018426000001ns", "4611686018426999999ns", "4611686018427000001ns",
    "4611686018426000us", "4611686018426999us", "4611686018427000us",
    "P53367DT0.000000001S", "P53367DT0.0000000001S", "P53367DT0.5S",
)

for (input in durationInputs) {
    check("duration.parse", input) {
        Duration.parse(input).toIsoString()
    }
}

val constructed = listOf(
    Duration.ZERO,
    Duration.parse("PT1S"),
    Duration.parse("PT1.5S"),
    Duration.parse("PT1.000000001S"),
    Duration.parse("-PT1.5S"),
    Duration.parse("P2DT3H4M5.678S"),
    Duration.parse("PT1M"),
    Duration.parse("PT3600S"),
    Duration.parse("PT60M"),
    Duration.parse("PT24H"),
    Duration.parse("P365D"),
    Duration.INFINITE,
    -Duration.INFINITE,
)
for (d in constructed) {
    check("duration.iso", d.toString()) { d.toIsoString() }
}

val durationSerializeInputs: List<Any> = listOf(
    "PT90M", "PT1.5S", "P1D", "1h 30m", 42, 1.5,
)
for (input in durationSerializeInputs) {
    check("duration.serialize", input.toString()) {
        GraphQLDurationAsString.coercing.serialize(input, ctx, Locale.ROOT)
    }
}

val longInputs = listOf("0", "1", "-1", "+1", "9223372036854775807", "-9223372036854775808",
    "9223372036854775808", "-9223372036854775809", " 1", "1 ", "", "1.0", "0x10", "007", "1_000", "--1", "abc")
for (input in longInputs) {
    check("long.parse", input) {
        GraphQLLongAsString.coercing.parseValue(input, ctx, Locale.ROOT)
    }
}
val longSerializeInputs: List<Any> = listOf(0L, 1L, -1L, Long.MAX_VALUE, Long.MIN_VALUE, 42, "abc")
for (input in longSerializeInputs) {
    check("long.serialize", input.toString()) {
        GraphQLLongAsString.coercing.serialize(input, ctx, Locale.ROOT)
    }
}

val cursorInputs = listOf("", "abc", "1", "1-2", "1-hello world", "héllo-🎉", "-", "--", "a-b-c", "\\-", "1\\-2")
for (input in cursorInputs) {
    check("cursor.parse", input) {
        (GraphQLCursor.coercing.parseValue(input, ctx, Locale.ROOT) as Cursor).value
    }
    check("cursor.literal", input) {
        (GraphQLCursor.coercing.parseLiteral(StringValue.newStringValue(input).build(), CoercedVariables.emptyVariables(), ctx, Locale.ROOT) as Cursor).value
    }
}
val cursorSerializeInputs: List<Any> = listOf(
    Cursor("abc-🎉"), "abc", 5,
)
for (input in cursorSerializeInputs) {
    check("cursor.serialize", input.toString()) {
        GraphQLCursor.coercing.serialize(input, ctx, Locale.ROOT)
    }
}

check("cursor.parseValue", "5") { GraphQLCursor.coercing.parseValue(5, ctx, Locale.ROOT) }
check("cursor.parseLiteral", "5") { GraphQLCursor.coercing.parseLiteral(IntValue.newIntValue(java.math.BigInteger.valueOf(5)).build(), CoercedVariables.emptyVariables(), ctx, Locale.ROOT) }
check("long.parseValue", "5") { GraphQLLongAsString.coercing.parseValue(5, ctx, Locale.ROOT) }
check("long.parseLiteral", "5") { GraphQLLongAsString.coercing.parseLiteral(IntValue.newIntValue(java.math.BigInteger.valueOf(5)).build(), CoercedVariables.emptyVariables(), ctx, Locale.ROOT) }
check("duration.parseValue", "5") { GraphQLDurationAsString.coercing.parseValue(5, ctx, Locale.ROOT) }
check("upload.parseValue", "abc") { GraphQLUpload.coercing.parseValue("abc", ctx, Locale.ROOT) }
check("upload.serialize", "abc") { GraphQLUpload.coercing.serialize("abc", ctx, Locale.ROOT) }

val splitInputs = listOf("", "1", "1-2", "1-2-3", "-2", "1-", "héllo-🎉", "1\\-2", "\\-", "a\\-b-c", "no-sep")
for (input in splitInputs) {
    check2("dash", input) { input.substringBefore('-') to input.substringAfter('-') }
    check2("escaped", input) { input.substringBefore("\\-") to input.substringAfter("\\-") }
}

val sortOrders = listOf(
    SortOrder.ASC, SortOrder.DESC, SortOrder.ASC_NULLS_FIRST,
    SortOrder.DESC_NULLS_FIRST, SortOrder.ASC_NULLS_LAST, SortOrder.DESC_NULLS_LAST,
)
for (sortOrder in sortOrders) {
    check("reversed", sortOrder.toString()) { sortOrder.reversed() }
}
val maybeSwapSorts: List<SortOrder?> = listOf(null) + sortOrders
for (sortOrder in maybeSwapSorts) {
    check("maybeSwapNull", sortOrder.toString()) { sortOrder.maybeSwap(null) }
    check("maybeSwapValue", sortOrder.toString()) { sortOrder.maybeSwap(1) }
}

File("expected.txt").writeText(lines.joinToString("\n") + "\n", Charsets.UTF_8)