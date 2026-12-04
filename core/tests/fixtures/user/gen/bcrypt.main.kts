import at.favre.lib.crypto.bcrypt.BCrypt
import java.io.File

val out = File("rust/core/tests/fixtures/user/gen/out")
out.mkdirs()

val seeded = "\$2b\$12\$xoBumBTMLl/qMnwGLibXTeujWUltbNnHIm74BROt249GvuLJoFmiW"
val verifyer = BCrypt.verifyer(BCrypt.Version.VERSION_2B)
val hasher = BCrypt.with(BCrypt.Version.VERSION_2B)

fun hex(bytes: ByteArray): String = bytes.joinToString("") { "%02x".format(it.toInt() and 0xff) }

val lines = mutableListOf<String>()
fun record(
    label: String,
    password: String,
    hash: String,
) {
    val verified = verifyer.verify(password.toCharArray(), hash.toCharArray()).verified
    lines += listOf(label, hex(password.toByteArray(Charsets.UTF_8)), hash, verified.toString()).joinToString("|")
}

record("seed", "password", seeded)
record("seed-wrong", "admin", seeded)
record("seed-empty", "", seeded)

for (password in listOf("password", "pässwörd-😀", "", "line\nbreak", "\u0000nul")) {
    val hash = hasher.hashToString(12, password.toCharArray())
    record("salted", password, hash)
    record("salted-wrong", "wrong", hash)
}

File(out, "bcrypt.txt").writeText(lines.joinToString("\n", postfix = "\n"), Charsets.UTF_8)
println("wrote bcrypt.txt")