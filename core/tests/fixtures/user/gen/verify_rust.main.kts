import at.favre.lib.crypto.bcrypt.BCrypt
import com.auth0.jwt.JWT
import com.auth0.jwt.algorithms.Algorithm
import java.io.File

val out = File("rust/core/tests/fixtures/user/gen/out")

val secret = "rust-port-secret-0123456789"
val token = File(out, "rust-access-token.txt").readText().trim()
val verified = JWT.require(Algorithm.HMAC256(secret)).build().verify(token)
check(verified.subject == "1") { "subject ${verified.subject}" }
check(verified.issuer == "suwayomi-server") { "issuer ${verified.issuer}" }
check(verified.audience == listOf("suwayomi-server-api")) { "audience ${verified.audience}" }
check(verified.getClaim("token_type").asString() == "access")
check(verified.getClaim("roles").asList(String::class.java) == listOf("ADMIN"))
check(verified.getClaim("permissions").asList(String::class.java).isEmpty())
check(verified.getClaim("token_version").asInt() == 0)
check(verified.expiresAtAsInstant.epochSecond == 4_000_000_300L)

val (hash, hex) = File(out, "rust-bcrypt-hash.txt").readText().trim().split("|")
val password = hex.chunked(2).map { it.toInt(16).toByte() }.toByteArray().toString(Charsets.UTF_8)
check(password == "reverse-😀") { "password $password" }
check(BCrypt.verifyer(BCrypt.Version.VERSION_2B).verify(password.toCharArray(), hash.toCharArray()).verified)
check(!BCrypt.verifyer(BCrypt.Version.VERSION_2B).verify("wrong".toCharArray(), hash.toCharArray()).verified)

println("rust jwt and bcrypt fixtures verify under the original library")