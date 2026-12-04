import com.auth0.jwt.JWT
import com.auth0.jwt.algorithms.Algorithm
import java.io.File
import java.time.Instant

val out = File("rust/core/tests/fixtures/user/gen/out")
out.mkdirs()

val secret = "rust-port-secret-0123456789"
val algorithm = Algorithm.HMAC256(secret)
val audience = "suwayomi-server-api"
val issuer = "suwayomi-server"
val future = Instant.ofEpochSecond(4102444800L)
val issued = Instant.ofEpochSecond(1700000000L)
val past = Instant.ofEpochSecond(1000000000L)

fun write(
    name: String,
    token: String,
) {
    File(out, name).writeText(token, Charsets.UTF_8)
}

val access =
    JWT
        .create()
        .withIssuer(issuer)
        .withAudience(audience)
        .withSubject("42")
        .withIssuedAt(issued)
        .withClaim("token_type", "access")
        .withExpiresAt(future)
        .withClaim("roles", listOf("USER"))
        .withClaim("permissions", listOf("DOWNLOAD_CHAPTERS", "ACCESS_NSFW"))
        .withClaim("token_version", 7)
        .sign(algorithm)
write("jwt-access.txt", access)

val adminAccess =
    JWT
        .create()
        .withIssuer(issuer)
        .withAudience(audience)
        .withSubject("1")
        .withIssuedAt(issued)
        .withClaim("token_type", "access")
        .withExpiresAt(future)
        .withClaim("roles", listOf("ADMIN", "USER"))
        .withClaim("permissions", listOf<String>())
        .withClaim("token_version", 0)
        .sign(algorithm)
write("jwt-admin-access.txt", adminAccess)

val refresh =
    JWT
        .create()
        .withIssuer(issuer)
        .withAudience(audience)
        .withSubject("42")
        .withIssuedAt(issued)
        .withClaim("token_type", "refresh")
        .withExpiresAt(future)
        .withClaim("token_version", 7)
        .sign(algorithm)
write("jwt-refresh.txt", refresh)

val expired =
    JWT
        .create()
        .withIssuer(issuer)
        .withAudience(audience)
        .withSubject("42")
        .withIssuedAt(issued)
        .withClaim("token_type", "access")
        .withExpiresAt(past)
        .withClaim("roles", listOf("USER"))
        .withClaim("permissions", listOf<String>())
        .withClaim("token_version", 7)
        .sign(algorithm)
write("jwt-expired.txt", expired)

val wrongAudience =
    JWT
        .create()
        .withIssuer(issuer)
        .withAudience("someone-else")
        .withSubject("42")
        .withIssuedAt(issued)
        .withClaim("token_type", "access")
        .withExpiresAt(future)
        .withClaim("roles", listOf("USER"))
        .withClaim("permissions", listOf<String>())
        .withClaim("token_version", 7)
        .sign(algorithm)
write("jwt-wrong-audience.txt", wrongAudience)

val noVersion =
    JWT
        .create()
        .withIssuer(issuer)
        .withAudience(audience)
        .withSubject("42")
        .withIssuedAt(issued)
        .withClaim("token_type", "access")
        .withExpiresAt(future)
        .withClaim("roles", listOf("USER"))
        .withClaim("permissions", listOf<String>())
        .sign(algorithm)
write("jwt-no-version.txt", noVersion)

val unknownRole =
    JWT
        .create()
        .withIssuer(issuer)
        .withAudience(audience)
        .withSubject("42")
        .withIssuedAt(issued)
        .withClaim("token_type", "access")
        .withExpiresAt(future)
        .withClaim("roles", listOf("SUPERUSER", "USER"))
        .withClaim("permissions", listOf("DOWNLOAD_CHAPTERS", "MADE_UP"))
        .withClaim("token_version", 7)
        .sign(algorithm)
write("jwt-unknown-role.txt", unknownRole)

val foreignSecret =
    JWT
        .create()
        .withIssuer(issuer)
        .withAudience(audience)
        .withSubject("42")
        .withIssuedAt(issued)
        .withClaim("token_type", "access")
        .withExpiresAt(future)
        .withClaim("roles", listOf("USER"))
        .withClaim("permissions", listOf<String>())
        .withClaim("token_version", 7)
        .sign(Algorithm.HMAC256("another-secret"))
write("jwt-foreign-secret.txt", foreignSecret)

println("wrote jwt fixtures")