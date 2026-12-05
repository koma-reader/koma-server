import eu.kanade.tachiyomi.source.model.Filter
import eu.kanade.tachiyomi.source.model.MangasPage
import eu.kanade.tachiyomi.source.model.Page
import eu.kanade.tachiyomi.source.model.SChapterImpl
import eu.kanade.tachiyomi.source.model.SMangaImpl
import eu.kanade.tachiyomi.source.model.UpdateStrategy
import kotlinx.coroutines.runBlocking
import suwayomi.tachidesk.manga.impl.util.source.StubSource

val manga = SMangaImpl()
manga.url = ""
manga.title = "\u6f2b\u753b \uD83C\uDF8C"
manga.status = -7
manga.initialized = true
println("manga.url.blank=" + manga.url.isBlank())
println("manga.title.codepoints=" + manga.title.codePoints().toArray().joinToString(","))
println("manga.status=" + manga.status)
println("manga.update_strategy=" + manga.update_strategy)
println("manga.initialized=" + manga.initialized)
println("manga.memo=" + manga.memo)
println("manga.thumbnail_url=" + manga.thumbnail_url)
println("manga.artist=" + manga.artist)
println("manga.author=" + manga.author)
println("manga.description=" + manga.description)
println("manga.genre=" + manga.genre)

val defaultManga = SMangaImpl()
println("manga.default.status=" + defaultManga.status)
println("manga.default.update_strategy=" + defaultManga.update_strategy)
println("manga.default.initialized=" + defaultManga.initialized)
println("manga.default.memo=" + defaultManga.memo)

val chapter = SChapterImpl()
chapter.url = ""
chapter.name = "\uD83D\uDE00"
chapter.chapter_number = 10.1f
println("chapter.url.blank=" + chapter.url.isBlank())
println("chapter.name.codepoints=" + chapter.name.codePoints().toArray().joinToString(","))
println("chapter.chapter_number=" + chapter.chapter_number)
println("chapter.default.chapter_number=" + SChapterImpl().chapter_number)
println("chapter.default.date_upload=" + SChapterImpl().date_upload)
println("chapter.scanlator=" + chapter.scanlator)
println("chapter.memo=" + chapter.memo)
chapter.chapter_number = -1f
println("chapter.negative_number=" + chapter.chapter_number)
chapter.date_upload = Long.MAX_VALUE
println("chapter.date_upload.max=" + chapter.date_upload)

val page = Page(-3)
println("page.index=" + page.index)
println("page.url.blank=" + page.url.isBlank())
println("page.imageUrl=" + page.imageUrl)
val pageWithImage = Page(Int.MAX_VALUE, "", "https://x/\uD83D\uDE00.jpg")
println("page.max.index=" + pageWithImage.index)
println("page.imageUrl.emoji=" + pageWithImage.imageUrl)

val pageResult = MangasPage(listOf(manga), true)
println("mangasPage.size=" + pageResult.mangas.size)
println("mangasPage.hasNextPage=" + pageResult.hasNextPage)
val emptyPage = MangasPage(emptyList(), false)
println("mangasPage.empty.size=" + emptyPage.mangas.size)
println("mangasPage.empty.hasNextPage=" + emptyPage.hasNextPage)

val stub = StubSource(9223372036854775806L)
println("stub.name=" + stub.name)
println("stub.lang=" + stub.lang)
println("stub.supportsLatest=" + stub.supportsLatest)
println("stub.toString=" + stub.toString())
println("stub.filters.size=" + stub.getFilterList().size)
try {
    runBlocking { stub.getPopularManga(1) }
} catch (e: Exception) {
    println("stub.error=" + e.message)
}
try {
    runBlocking { stub.getPageList(SChapterImpl()) }
} catch (e: Exception) {
    println("stub.page.error=" + e.message)
}

println("tristate.ignore=" + Filter.TriState.STATE_IGNORE)
println("tristate.include=" + Filter.TriState.STATE_INCLUDE)
println("tristate.exclude=" + Filter.TriState.STATE_EXCLUDE)
println("update.always=" + UpdateStrategy.ALWAYS_UPDATE)
println("update.once=" + UpdateStrategy.ONLY_FETCH_ONCE)
val sort = Filter.Sort.Selection(3, false)
println("sort.index=" + sort.index)
println("sort.ascending=" + sort.ascending)