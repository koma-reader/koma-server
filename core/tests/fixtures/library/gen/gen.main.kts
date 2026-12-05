import kotlinx.serialization.json.JsonObject
import org.jetbrains.exposed.v1.core.DatabaseConfig
import org.jetbrains.exposed.v1.core.ExperimentalKeywordApi
import org.jetbrains.exposed.v1.core.SortOrder
import org.jetbrains.exposed.v1.core.and
import org.jetbrains.exposed.v1.core.eq
import org.jetbrains.exposed.v1.core.inList
import org.jetbrains.exposed.v1.jdbc.Database
import org.jetbrains.exposed.v1.jdbc.batchInsert
import org.jetbrains.exposed.v1.jdbc.deleteWhere
import org.jetbrains.exposed.v1.jdbc.insert
import org.jetbrains.exposed.v1.jdbc.insertAndGetId
import org.jetbrains.exposed.v1.jdbc.selectAll
import org.jetbrains.exposed.v1.jdbc.transactions.transaction
import org.jetbrains.exposed.v1.jdbc.update
import suwayomi.tachidesk.global.model.table.UserAccountTable
import suwayomi.tachidesk.manga.impl.Category
import suwayomi.tachidesk.manga.impl.CategoryManga
import suwayomi.tachidesk.manga.impl.Library
import suwayomi.tachidesk.manga.model.dataclass.CategoryDataClass
import suwayomi.tachidesk.manga.model.dataclass.MangaDataClass
import suwayomi.tachidesk.manga.model.table.CategoryMangaTable
import suwayomi.tachidesk.manga.model.table.CategoryTable
import suwayomi.tachidesk.manga.model.table.ChapterTable
import suwayomi.tachidesk.manga.model.table.ChapterUserTable
import suwayomi.tachidesk.manga.model.table.MangaTable
import suwayomi.tachidesk.manga.model.table.MangaUserTable
import suwayomi.tachidesk.manga.model.table.toDataClass
import suwayomi.tachidesk.server.ServerConfig
import suwayomi.tachidesk.server.database.databaseUp
import suwayomi.tachidesk.server.settings.SettingsRegistry
import suwayomi.tachidesk.server.util.ConfigTypeRegistration
import xyz.nulldev.ts.config.CONFIG_PREFIX
import xyz.nulldev.ts.config.GlobalConfigManager
import java.io.File
import java.nio.file.Files

val dataRoot = Files.createTempDirectory("suwayomi-gen").toAbsolutePath().toString()
System.setProperty("$CONFIG_PREFIX.server.rootDir", dataRoot)
SettingsRegistry.clear()
ConfigTypeRegistration.registerCustomTypes()
GlobalConfigManager.registerModule(ServerConfig.register { GlobalConfigManager.config })

val dbConfig =
    DatabaseConfig {
        useNestedTransactions = true
        @OptIn(ExperimentalKeywordApi::class)
        preserveKeywordCasing = false
    }

val out = StringBuilder()

fun emit(key: String, value: Any?) {
    out.append(key).append('\t').append(value ?: "").append('\n')
}

fun <T> nullable(value: T?): String = if (value == null) "<null>" else value.toString()

var counter = 0

fun fresh(): Database {
    counter += 1
    val db = Database.connect("jdbc:h2:mem:gen$counter;DB_CLOSE_DELAY=-1;", "org.h2.Driver", databaseConfig = dbConfig)
    databaseUp(db)
    return db
}

fun cat(name: String, order: Int = 0, user: Int = 1, isDefault: Boolean = false): Int =
    CategoryTable.insertAndGetId {
        it[CategoryTable.name] = name
        it[CategoryTable.order] = order
        it[CategoryTable.user] = user
        it[CategoryTable.isDefault] = isDefault
    }.value

fun manga(title: String, source: Long = 0, genre: String? = null, status: Int = 0, strategy: String = "ALWAYS_UPDATE"): Int =
    MangaTable.insertAndGetId {
        it[url] = title
        it[MangaTable.title] = title
        it[sourceReference] = source
        it[MangaTable.genre] = genre
        it[MangaTable.status] = status
        it[updateStrategy] = strategy
        it[memo] = JsonObject(emptyMap())
    }.value

fun libraryManga(title: String, user: Int = 1, source: Long = 0): Int {
    val id = manga(title, source)
    MangaUserTable.insert {
        it[manga] = id
        it[MangaUserTable.user] = user
        it[inLibrary] = true
    }
    return id
}

fun chapters(mangaId: Int, amount: Int, read: Boolean, start: Int = 1, user: Int = 1) {
    val numbers = (0 until amount).map { it + start }
    val ids =
        ChapterTable.batchInsert(numbers) { number ->
            this[ChapterTable.url] = "$mangaId-$number"
            this[ChapterTable.name] = "$number"
            this[ChapterTable.sourceOrder] = number
            this[ChapterTable.manga] = mangaId
            this[ChapterTable.memo] = JsonObject(emptyMap())
        }.map { it[ChapterTable.id].value }
    ChapterUserTable.batchInsert(ids) {
        this[ChapterUserTable.chapter] = it
        this[ChapterUserTable.user] = user
        this[ChapterUserTable.isRead] = read
    }
}

fun categoriesOf(user: Int): List<CategoryDataClass> =
    CategoryTable.selectAll().where { CategoryTable.user eq user }.map { CategoryTable.toDataClass(it) }

fun removeCategoryDb(user: Int, categoryId: Int) {
    if (categoryId == Category.getDefaultCategoryId(user)) return
    CategoryTable.deleteWhere { (CategoryTable.id eq categoryId) and (CategoryTable.user eq user) }
    Category.normalizeCategories(user)
}

fun categoryShape(category: CategoryDataClass): String =
    "${category.id}/${category.order}/${category.name}/${category.default}/${category.includeInUpdate.value}/${category.includeInDownload.value}/${category.isDefaultCategory}"

fun genreShape(genre: List<String>): String = genre.joinToString(";") { "[$it]" }

fun mangaShape(manga: MangaDataClass): String =
    listOf(
        manga.id,
        manga.sourceId,
        manga.url,
        manga.title,
        nullable(manga.thumbnailUrl),
        manga.thumbnailUrlLastFetched,
        manga.initialized,
        nullable(manga.artist),
        nullable(manga.author),
        nullable(manga.description),
        genreShape(manga.genre),
        manga.status,
        nullable(manga.realUrl),
        nullable(manga.lastFetchedAt),
        nullable(manga.chaptersLastFetchedAt),
        manga.updateStrategy,
        nullable(manga.unreadCount),
        nullable(manga.downloadCount),
        nullable(manga.chapterCount),
        nullable(manga.lastReadAt),
        manga.memo.toString(),
    ).joinToString("/")

run {
    val db = fresh()
    transaction(db) {
        val ids = Category.createCategories(1, listOf("foo", "bar", "FOO", "Default", "", "漫画🎌", "İstanbul", "straße", "STRASSE"))
        emit("create.ids", ids.joinToString(","))
        emit("create.list", Category.getCategoryList(1, true).joinToString("|") { categoryShape(it) })
        val ids2 = Category.createCategories(1, listOf("FOO", "BAR", "baz", "STRASSE", "default"))
        emit("create.ids2", ids2.joinToString(","))
        emit("create.list2", Category.getCategoryList(1, true).joinToString("|") { categoryShape(it) })
        val ids3 = Category.createCategories(1, listOf("baz", "Baz", "BAZ", "BAZ."))
        emit("create.ids3", ids3.joinToString(","))
        emit("create.list3", Category.getCategoryList(1, true).joinToString("|") { categoryShape(it) })
        val sameCall = Category.createCategories(1, listOf("newone", "NEWONE"))
        emit("create.same-call-ids", sameCall.joinToString(","))
        emit("create.same-call-names", Category.getCategoryList(1, true).filter { it.name.equals("newone", true) || it.name.equals("NEWONE", true) }.joinToString(",") { it.name })
    }
}

run {
    val db = fresh()
    transaction(db) {
        Category.createCategory(1, "İstanbul")
        emit("create.turkish.before", Category.getCategoryList(1, true).joinToString(",") { it.name })
        val failure =
            try {
                Category.createCategories(1, listOf("baz", "İSTANBUL"))
                "none"
            } catch (e: Throwable) {
                e::class.simpleName ?: "error"
            }
        emit("create.turkish.error", failure)
        emit("create.turkish.after", Category.getCategoryList(1, true).joinToString(",") { it.name })
    }
}

run {
    val db = fresh()
    transaction(db) {
        Category.createCategories(1, listOf("foo", "bar", "FOO", "Default", "", "漫画🎌", "İstanbul", "straße", "STRASSE"))
        emit("clean.ids2", Category.createCategories(1, listOf("FOO", "BAR", "baz", "STRASSE", "default")).joinToString(","))
        emit("clean.list2", Category.getCategoryList(1, true).joinToString("|") { categoryShape(it) })
        emit("clean.ids3", Category.createCategories(1, listOf("baz", "Baz", "BAZ", "BAZ.")).joinToString(","))
        emit("clean.list3", Category.getCategoryList(1, true).joinToString("|") { categoryShape(it) })
    }
}

run {
    val db = fresh()
    transaction(db) {
        Category.createCategories(1, listOf("İstanbul"))
        val failure =
            try {
                Category.createCategories(1, listOf("İSTANBUL"))
                "none"
            } catch (e: Exception) {
                e::class.simpleName ?: "error"
            }
        emit("unicode-error", failure)
        emit("unicode-error-list", Category.getCategoryList(1, true).joinToString("|") { categoryShape(it) })
    }
}

run {
    val db = fresh()
    transaction(db) {
        val default = Category.getDefaultCategoryId(1)!!
        Category.updateCategory(1, default, "Renamed", false, null, null)
        emit("update.default1", Category.getDefaultCategory(1)!!.let { categoryShape(it) })
        Category.updateCategory(1, default, null, null, 1, 0)
        emit("update.default2", Category.getDefaultCategory(1)!!.let { categoryShape(it) })
        val id = Category.createCategory(1, "Bar")
        Category.updateCategory(1, id, "Baz", true, 1, 0)
        emit("update.normal1", Category.getCategoryById(1, id)!!.let { categoryShape(it) })
        Category.updateCategory(1, id, "dEfAuLt", false, null, null)
        emit("update.normal2", Category.getCategoryById(1, id)!!.let { categoryShape(it) })
        Category.updateCategory(1, 9999, "Nope", true, 1, 1)
        emit("update.unknown-count", categoriesOf(1).size)
        UserAccountTable.insert {
            it[username] = "other"
            it[password] = "x"
        }
        val other = cat("Other", 5, 2)
        Category.updateCategory(1, other, "Hijack", true, 1, 1)
        emit("update.other-user", Category.getCategoryById(2, other)!!.let { categoryShape(it) })
    }
}

run {
    val db = fresh()
    transaction(db) {
        val foo = Category.createCategory(1, "foo")
        val bar = Category.createCategory(1, "bar")
        val baz = Category.createCategory(1, "baz")
        emit("reorder.before", Category.getCategoryList(1, true).joinToString(",") { "${it.name}:${it.order}" })
        Category.reorderCategory(1, 1, 2)
        emit("reorder.after12", Category.getCategoryList(1, true).joinToString(",") { "${it.name}:${it.order}" })
        Category.reorderCategory(1, 3, 1)
        emit("reorder.after31", Category.getCategoryList(1, true).joinToString(",") { "${it.name}:${it.order}" })
        Category.reorderCategory(1, 0, 1)
        emit("reorder.zero", Category.getCategoryList(1, true).joinToString(",") { "${it.name}:${it.order}" })
        val failure =
            try {
                Category.reorderCategory(1, 9, 1)
                "none"
            } catch (e: Throwable) {
                e::class.simpleName ?: "error"
            }
        emit("reorder.out-of-range", failure)
        emit("reorder.after-out-of-range", Category.getCategoryList(1, true).joinToString(",") { "${it.name}:${it.order}" })
        removeCategoryDb(1, bar)
        emit("reorder.removed-bar", Category.getCategoryList(1, true).joinToString(",") { "${it.name}:${it.order}" })
        emit("reorder.foo-baz", "$foo-$baz")
    }
}

run {
    val db = fresh()
    transaction(db) {
        Category.createCategory(1, "a")
        Category.createCategory(1, "b")
        Category.createCategory(1, "c")
        listOf("a" to 0, "b" to 1, "c" to 2).forEach { (name, order) ->
            CategoryTable.update({ CategoryTable.name eq name }) { it[CategoryTable.order] = order }
        }
        val cId = Category.getCategoryList(1).first { it.name == "c" }.id
        Category.moveCategoryToPosition(1, cId, 1)
        emit("move.zero-based", Category.getCategoryList(1, true).joinToString(",") { "${it.name}:${it.order}" })
        Category.moveCategoryToPosition(1, cId, 99)
        emit("move.beyond", Category.getCategoryList(1, true).joinToString(",") { "${it.name}:${it.order}" })
        Category.moveCategoryToPosition(1, Category.getDefaultCategoryId(1)!!, 1)
        emit("move.default", Category.getCategoryList(1, true).joinToString(",") { "${it.name}:${it.order}" })
        Category.moveCategoryToPosition(1, 9999, 1)
        emit("move.missing", Category.getCategoryList(1, true).joinToString(",") { "${it.name}:${it.order}" })
        val failure =
            try {
                Category.moveCategoryToPosition(1, cId, 0)
                "none"
            } catch (e: Throwable) {
                "${e::class.simpleName}:${e.message}"
            }
        emit("move.zero-position", failure)
    }
}

run {
    val db = fresh()
    transaction(db) {
        emit("visibility.none", Category.getCategoryList(1).any { it.isDefaultCategory })
        val mangaId = libraryManga("VisManga")
        emit("visibility.uncategorized", Category.getCategoryList(1).any { it.isDefaultCategory })
        val categoryId = Category.createCategory(1, "Cat")
        CategoryManga.addMangaToCategory(1, mangaId, categoryId)
        emit("visibility.categorized", Category.getCategoryList(1).any { it.isDefaultCategory })
        emit("visibility.include-default", Category.getCategoryList(1, true).joinToString(",") { it.name })
        emit("default.count", categoriesOf(1).count { it.isDefaultCategory })
        val failure =
            try {
                CategoryTable.insert {
                    it[CategoryTable.name] = "Second Default"
                    it[CategoryTable.isDefaultCategory] = true
                    it[CategoryTable.user] = 1
                }
                "none"
            } catch (e: Throwable) {
                e::class.simpleName ?: "error"
            }
        emit("default.second.error", failure)
    }
}

run {
    val db = fresh()
    transaction(db) {
        val id = libraryManga("M")
        emit("remove.default-visible0", Category.getCategoryList(1).any { it.isDefaultCategory })
        val category = Category.createCategory(1, "Cat")
        CategoryManga.addMangaToCategory(1, id, category)
        emit("remove.default-visible1", Category.getCategoryList(1).any { it.isDefaultCategory })
        emit("remove.mappings0", CategoryManga.getMangaCategories(1, id).joinToString(",") { it.name })
        removeCategoryDb(1, category)
        emit("remove.mappings1", CategoryManga.getMangaCategories(1, id).joinToString(",") { it.name })
        emit("remove.default-visible2", Category.getCategoryList(1).any { it.isDefaultCategory })
        emit("remove.in-library", Category.getCategorySize(1, Category.getDefaultCategoryId(1)!!))
        removeCategoryDb(1, Category.getDefaultCategoryId(1)!!)
        emit("remove.default-stays", Category.getDefaultCategory(1)!!.name)
    }
}

run {
    val db = fresh()
    transaction(db) {
        val default = Category.getDefaultCategoryId(1)!!
        val id = libraryManga("Psyren", source = 7)
        MangaTable.update({ MangaTable.id eq id }) {
            it[genre] = "Action, Adventure ,🎌"
            it[status] = 2
            it[artist] = ""
            it[MangaTable.author] = "著者"
            it[realUrl] = ""
            it[lastFetchedAt] = 100
            it[chaptersLastFetchedAt] = 200
        }
        chapters(id, 10, true)
        val first = CategoryManga.getCategoryMangaList(1, default)
        emit("list.default0.size", first.size)
        emit("list.default0.row", mangaShape(first[0]))
        chapters(id, 10, false, start = 11)
        val second = CategoryManga.getCategoryMangaList(1, default)
        emit("list.default1.size", second.size)
        emit("list.default1.row", mangaShape(second[0]))
        val named = Category.createCategory(1, "Old")
        emit("list.named-empty", CategoryManga.getCategoryMangaList(1, named).size)
        CategoryManga.addMangaToCategory(1, id, named)
        val moved = CategoryManga.getCategoryMangaList(1, named)
        emit("list.named.size", moved.size)
        emit("list.named.unread", moved[0].unreadCount)
        emit("list.after-move-default", CategoryManga.getCategoryMangaList(1, default).size)
        val chapterIds = ChapterTable.selectAll().where { ChapterTable.manga eq id }.map { it[ChapterTable.id].value }.sorted()
        ChapterUserTable.update({ ChapterUserTable.chapter inList chapterIds.take(3) }) {
            it[isDownloaded] = true
            it[lastReadAt] = 123
        }
        ChapterUserTable.update({ ChapterUserTable.chapter eq chapterIds[5] }) { it[lastReadAt] = 999 }
        val counted = CategoryManga.getCategoryMangaList(1, named)
        emit("list.counts", "${counted[0].unreadCount}/${counted[0].downloadCount}/${counted[0].chapterCount}/${counted[0].lastReadAt}")
        emit("list.size", Category.getCategorySize(1, named))
        emit("list.default-size", Category.getCategorySize(1, default))
    }
}

run {
    val db = fresh()
    transaction(db) {
        val default = Category.getDefaultCategoryId(1)!!
        val a = libraryManga("A")
        val b = libraryManga("B")
        val c = manga("C")
        MangaUserTable.insert {
            it[manga] = c
            it[user] = 1
            it[inLibrary] = false
        }
        emit("size.default", Category.getCategorySize(1, default))
        val category = Category.createCategory(1, "Sized")
        CategoryManga.addMangaToCategory(1, a, category)
        CategoryManga.addMangaToCategory(1, c, category)
        emit("size.named", Category.getCategorySize(1, category))
        emit("size.default2", Category.getCategorySize(1, default))
        emit("size.missing", Category.getCategorySize(1, 424242))
    }
}

run {
    val db = fresh()
    transaction(db) {
        UserAccountTable.insert {
            it[username] = "second"
            it[password] = "x"
        }
        val first = Category.createCategory(1, "A")
        val second = Category.createCategory(1, "B")
        Category.modifyMeta(1, first, "k", "v")
        emit("meta.single", Category.getCategoryMetaMap(1, first).entries.joinToString(",") { "${it.key}=${it.value}" })
        Category.modifyMeta(1, first, "k", "v2")
        emit("meta.updated", Category.getCategoryMetaMap(1, first).entries.joinToString(",") { "${it.key}=${it.value}" })
        Category.modifyCategoriesMetas(
            1,
            mapOf(first to mapOf("x" to "1", "🎌" to "値"), second to mapOf("y" to "")),
        )
        val maps = Category.getCategoriesMetaMaps(1, listOf(first, second, 424242))
        emit("meta.maps", maps.entries.joinToString("|") { (id, entries) -> "$id:" + entries.entries.joinToString(",") { "${it.key}=${it.value}" } })
        emit("meta.missing-default", maps.getValue(424242).size)
        val secondUserCategory = cat("U2", 0, 2)
        Category.modifyMeta(2, secondUserCategory, "who", "two")
        emit("meta.user1-untouched", Category.getCategoryMetaMap(1, secondUserCategory).size)
        emit("meta.user2", Category.getCategoryMetaMap(2, secondUserCategory).entries.joinToString(",") { "${it.key}=${it.value}" })
    }
}

run {
    val db = fresh()
    transaction(db) {
        val first = libraryManga("First")
        val before = MangaUserTable.selectAll().where { MangaUserTable.manga eq first }.first()[MangaUserTable.inLibraryAt]
        emit("library.in-library-at", before > 0)
        Library.addMangaToLibrary(1, first)
        emit("library.added-twice", MangaUserTable.selectAll().where { MangaUserTable.manga eq first }.count())
        emit("library.categories-first", CategoryMangaTable.selectAll().where { CategoryMangaTable.manga eq first }.count())
        val landing = cat("Landing", 1, 1, true)
        val second = manga("Second")
        Library.addMangaToLibrary(1, second)
        emit("library.landing", CategoryMangaTable.selectAll().where { CategoryMangaTable.manga eq second }.map { it[CategoryMangaTable.category].value }.joinToString(","))
        val secondRow = MangaUserTable.selectAll().where { (MangaUserTable.manga eq second) and (MangaUserTable.user eq 1) }.first()
        emit("library.second-in-library-at", secondRow[MangaUserTable.inLibraryAt] > 0)
        emit("library.second-in-library", secondRow[MangaUserTable.inLibrary])
        UserAccountTable.insert {
            it[username] = "third"
            it[password] = "x"
        }
        val third = manga("Third")
        val otherCategory = cat("Other", 0, 2)
        CategoryMangaTable.insert {
            it[CategoryMangaTable.manga] = third
            it[CategoryMangaTable.category] = otherCategory
            it[CategoryMangaTable.user] = 2
        }
        Library.addMangaToLibrary(1, third)
        emit("library.other-user-blocks", CategoryMangaTable.selectAll().where { CategoryMangaTable.manga eq third }.count())
        val inLibrary = MangaUserTable.selectAll().where { (MangaUserTable.manga eq third) and (MangaUserTable.user eq 1) }.first()[MangaUserTable.inLibrary]
        emit("library.third-in-library", inLibrary)
        Library.removeMangaFromLibrary(1, third)
        emit("library.third-removed", MangaUserTable.selectAll().where { (MangaUserTable.manga eq third) and (MangaUserTable.user eq 1) }.first()[MangaUserTable.inLibrary])
        Library.removeMangaFromLibrary(1, third)
        emit("library.third-removed-twice", MangaUserTable.selectAll().where { (MangaUserTable.manga eq third) and (MangaUserTable.user eq 1) }.first()[MangaUserTable.inLibrary])
        emit("library.landing-id", landing)
        emit("library.categories-after-remove", CategoryMangaTable.selectAll().where { CategoryMangaTable.manga eq third }.count())
    }
}

run {
    val db = fresh()
    transaction(db) {
        val statuses = listOf(-1, 0, 1, 2, 3, 4, 5, 6, 7, 99)
        val ids = statuses.map { manga("s$it", status = it) }
        val default = Category.getDefaultCategoryId(1)!!
        emit("status", ids.mapIndexed { index, id ->
            MangaUserTable.insert {
                it[manga] = id
                it[user] = 1
                it[inLibrary] = true
            }
            "$index:" + CategoryManga.getCategoryMangaList(1, default).first { it.id == id }.status
        }.joinToString(","))
        val empty = manga("empty")
        MangaTable.update({ MangaTable.id eq empty }) { it[genre] = "" }
        val nullGenre = manga("null")
        MangaUserTable.insert {
            it[manga] = nullGenre
            it[user] = 1
            it[inLibrary] = true
        }
        MangaUserTable.insert {
            it[manga] = empty
            it[user] = 1
            it[inLibrary] = true
        }
        val rows = CategoryManga.getCategoryMangaList(1, default).associateBy { it.id }
        emit("genre.empty", genreShape(rows[empty]!!.genre))
        emit("genre.null", genreShape(rows[nullGenre]!!.genre))
        val split = manga("split")
        MangaTable.update({ MangaTable.id eq split }) { it[genre] = "a, b ,,c" }
        MangaUserTable.insert {
            it[manga] = split
            it[user] = 1
            it[inLibrary] = true
        }
        val splitRow = CategoryManga.getCategoryMangaList(1, default).first { it.id == split }
        emit("genre.split", genreShape(splitRow.genre))
        val broken = manga("broken")
        MangaTable.update({ MangaTable.id eq broken }) { it[updateStrategy] = "NOPE" }
        MangaUserTable.insert {
            it[manga] = broken
            it[user] = 1
            it[inLibrary] = true
        }
        val failure =
            try {
                CategoryManga.getCategoryMangaList(1, default)
                "none"
            } catch (e: Throwable) {
                e::class.simpleName ?: "error"
            }
        emit("status.broken-strategy", failure)
    }
}

run {
    val db = fresh()
    transaction(db) {
        val first = Category.createCategory(1, "First")
        val second = Category.createCategory(1, "Second")
        val id = libraryManga("Many")
        CategoryManga.addMangaToCategories(1, id, listOf(first, second, Category.getDefaultCategoryId(1)!!))
        CategoryManga.addMangaToCategories(1, id, listOf(first, second))
        emit("mangas.categories", CategoryManga.getMangaCategories(1, id).joinToString(",") { "${it.name}:${it.order}" })
        emit("mangas.categories-other", CategoryManga.getMangaCategories(2, id).size)
        val maps = CategoryManga.getMangasCategories(1, listOf(id))
        emit("mangas.maps", maps.entries.joinToString("|") { (mangaId, categories) -> "$mangaId:" + categories.joinToString(",") { it.name } })
        emit("mangas.maps-missing", CategoryManga.getMangasCategories(1, listOf(id, 424242)).keys.joinToString(","))
        emit("mangas.delete-one", run { CategoryManga.removeMangaFromCategory(1, id, first); CategoryManga.getMangaCategories(1, id).joinToString(",") { it.name } })
        CategoryManga.removeMangaFromCategory(1, id, Category.getDefaultCategoryId(1)!!)
        emit("mangas.default-remove-noop", CategoryManga.getMangaCategories(1, id).size)
        CategoryManga.removeMangaFromAllCategories(1, id)
        emit("mangas.all-removed", CategoryManga.getMangaCategories(1, id).size)
    }
}

File("rust/core/tests/fixtures/library/gen/expected.txt").writeText(out.toString(), Charsets.UTF_8)
println("WROTE ${out.lineSequence().count()} LINES")
