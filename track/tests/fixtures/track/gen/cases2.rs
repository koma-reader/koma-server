pub const DATE_FORMAT_CASES: &[(i64, i32, &str)] = &[
    (0, 32400, "1970-01-01"),
    (1, 32400, "1970-01-01"),
    (-1, 32400, "1970-01-01"),
    (1_583_020_800_000, 32400, "2020-03-01"),
    (1_583_020_799_999, 32400, "2020-03-01"),
    (-2_208_988_800_000, 32400, "1900-01-01"),
    (253_402_300_799_999, 32400, "10000-01-01"),
    (1_234_567_890_123, 32400, "2009-02-14"),
    (1_583_020_800_123, 32400, "2020-03-01"),
];

pub const KITSU_DATE_FORMAT_CASES: &[(i64, i32, &str)] = &[
    (0, 32400, "1970-01-01T09:00:00.000Z"),
    (1, 32400, "1970-01-01T09:00:00.001Z"),
    (-1, 32400, "1970-01-01T08:59:59.999Z"),
    (1_583_020_800_000, 32400, "2020-03-01T09:00:00.000Z"),
    (1_583_020_799_999, 32400, "2020-03-01T08:59:59.999Z"),
    (-2_208_988_800_000, 32400, "1900-01-01T09:00:00.000Z"),
    (253_402_300_799_999, 32400, "10000-01-01T08:59:59.999Z"),
    (1_234_567_890_123, 32400, "2009-02-14T08:31:30.123Z"),
    (1_583_020_800_123, 32400, "2020-03-01T09:00:00.123Z"),
];

pub const DATE_PARSE_CASES: &[(i32, &str, Option<i64>)] = &[
    (32400, "2020-01-01", Some(1_577_804_400_000)),
    (32400, "2020-1-5", Some(1_578_150_000_000)),
    (32400, "2020-13-40", Some(1_612_796_400_000)),
    (32400, "2020-00-00", Some(1_575_039_600_000)),
    (32400, "2020-02-30", Some(1_582_988_400_000)),
    (32400, "20201-1-1", Some(575_314_758_000_000)),
    (32400, "2020-123-1", Some(1_898_521_200_000)),
    (32400, "2020-01-999", Some(1_664_031_600_000)),
    (32400, "2020-01-01T00:00:00", Some(1_577_804_400_000)),
    (32400, "2020-01-0", Some(1_577_718_000_000)),
    (32400, "1970-01-01", Some(-32_400_000)),
    (32400, "1969-12-31", Some(-118_800_000)),
    (32400, "2020--1-1", Some(1_572_534_000_000)),
    (32400, " 2020-01-01", Some(1_577_804_400_000)),
    (32400, "", None),
];

pub const KITSU_DATE_PARSE_CASES: &[(i32, &str, Option<i64>)] = &[
    (32400, "2020-01-01T00:00:00.000Z", Some(1_577_804_400_000)),
    (32400, "2020-01-01T25:70:99.9999Z", Some(1_577_898_708_999)),
    (32400, "2020-01-01T01:02:03.004Ztail", Some(1_577_808_123_004)),
    (32400, "2020-02-30T05:00:00.000Z", Some(1_583_006_400_000)),
    (32400, "2020-01-01T-1:00:00.000Z", Some(1_577_800_800_000)),
    (32400, "2020-01-01T00:00:00Z", None),
    (32400, "", None),
];

pub const STRICT_DATE_CASES: &[StrictDateCase] = &[
    (32400, Some(2020), Some(1), Some(1), Some(1_577_804_400_000)),
    (32400, Some(2020), Some(2), Some(30), None),
    (32400, Some(2020), Some(13), Some(1), None),
    (32400, Some(2020), Some(0), Some(5), None),
    (32400, Some(0), Some(1), Some(1), Some(-62_167_251_600_000)),
    (32400, Some(-5), Some(3), Some(4), Some(-62_319_661_200_000)),
    (32400, Some(2019), Some(12), Some(31), Some(1_577_718_000_000)),
    (32400, None, Some(1), Some(1), None),
];

pub const HTML_CASES: &[(&str, &str)] = &[
    ("<i>Hello</i> <b>world</b>", "Hello world"),
    ("line1<br>line2<br/>line3<br />line4", "line1\nline2\nline3\nline4"),
    ("a &amp; b &quot;q&quot; &#39;s&#39; &lt;x&gt; &mdash; &#x1F600; &nbsp;", "a & b \"q\" 's' <x> \u{2014} \u{1f600} \u{a0}"),
    ("  spaced   text  \n newline ", "spaced   text  \n newline "),
    ("<script>var x=1;</script>visible", "visible"),
    ("<!-- c -->after", "after"),
    ("&unknown; &amp", "&unknown; &"),
    ("\u{65e5}\u{672c}\u{8a9e} \u{1f600} <b>\u{592a}\u{5b57}</b>", "\u{65e5}\u{672c}\u{8a9e} \u{1f600} \u{592a}\u{5b57}"),
    ("x  <b>  y  </b>  z", "x    y    z"),
    ("", ""),
];

pub const ANILIST_REQUEST_CASES: &[&str] = &[
    "{\"query\":\"mutation AddManga($mangaId: Int, $progress: Int, $status: MediaListStatus, $private: Boolean) {\\nSaveMediaListEntry (mediaId: $mangaId, progress: $progress, status: $status, private: $private) {\\n   id\\n   status\\n}\\n}\\n\",\"variables\":{\"mangaId\":123456,\"progress\":4,\"status\":\"CURRENT\",\"private\":false}}",
    "{\"query\":\"mutation UpdateManga(\\n$listId: Int, $progress: Int, $status: MediaListStatus, $private: Boolean,\\n$score: Int, $startedAt: FuzzyDateInput, $completedAt: FuzzyDateInput\\n) {\\nSaveMediaListEntry(\\nid: $listId, progress: $progress, status: $status, private: $private,\\nscoreRaw: $score, startedAt: $startedAt, completedAt: $completedAt\\n) {\\nid\\nstatus\\nprogress\\n}\\n}\\n\",\"variables\":{\"listId\":987654,\"progress\":4,\"status\":\"CURRENT\",\"score\":7,\"startedAt\":{\"year\":2020,\"month\":3,\"day\":1},\"completedAt\":{\"year\":null,\"month\":null,\"day\":null},\"private\":false}}",
    "{\"query\":\"mutation DeleteManga($listId: Int) {\\nDeleteMediaListEntry(id: $listId) {\\ndeleted\\n}\\n}\\n\",\"variables\":{\"listId\":987654}}",
    "{\"query\":\"query Search($query: String) {\\nPage (perPage: 50) {\\nmedia(search: $query, type: MANGA, format_not_in: [NOVEL]) {\\nid\\nstaff {\\nedges {\\nrole\\nid\\nnode {\\nname {\\nfull\\nuserPreferred\\nnative\\n}\\n}\\n}\\n}\\ntitle {\\nuserPreferred\\n}\\ncoverImage {\\nlarge\\n}\\nformat\\nstatus\\nchapters\\ndescription\\nstartDate {\\nyear\\nmonth\\nday\\n}\\naverageScore\\n}\\n}\\n}\\n\",\"variables\":{\"query\":\"Tit\u{e9} \u{1f600} \\\"q\\\" \\\\ \\n\"}}",
    "{\"query\":\"query ($id: Int!, $manga_id: Int!) {\\nPage {\\nmediaList(userId: $id, type: MANGA, mediaId: $manga_id) {\\nid\\nstatus\\nscoreRaw: score(format: POINT_100)\\nprogress\\nprivate\\nstartedAt {\\nyear\\nmonth\\nday\\n}\\ncompletedAt {\\nyear\\nmonth\\nday\\n}\\nmedia {\\nid\\ntitle {\\nuserPreferred\\n}\\ncoverImage {\\nlarge\\n}\\nformat\\nstatus\\nchapters\\ndescription\\nstartDate {\\nyear\\nmonth\\nday\\n}\\nstaff {\\nedges {\\nrole\\nid\\nnode {\\nname {\\nfull\\nuserPreferred\\nnative\\n}\\n}\\n}\\n}\\n}\\n}\\n}\\n}\\n\",\"variables\":{\"id\":42,\"manga_id\":123456}}",
    "{\"query\":\"query User {\\nViewer {\\nid\\nmediaListOptions {\\nscoreFormat\\n}\\n}\\n}\\n\"}",
];

pub const ANILIST_URLS: &[&str] = &[
    "https://anilist.co/api/v2/oauth/authorize?client_id=16186&response_type=token",
    "https://anilist.co/manga/123456",
];

pub const MAL_URLS: &[&str] = &[
    "https://api.myanimelist.net/v2/manga/123456/my_list_status",
    "https://api.myanimelist.net/v2/manga?q=a%20b%26c%3Dd%2F%C3%A9%F0%9F%98%80&nsfw=true",
    "https://api.myanimelist.net/v2/manga/123456?fields=id%2Ctitle%2Csynopsis%2Cnum_chapters%2Cmean%2Cmain_picture%2Cstatus%2Cmedia_type%2Cstart_date",
    "https://api.myanimelist.net/v2/manga/123456?fields=num_chapters%2Cmy_list_status%7Bstart_date%2Cfinish_date%7D",
    "https://api.myanimelist.net/v2/users/@me/mangalist?fields=list_status%7Bstart_date%2Cfinish_date%7D&limit=250&offset=250",
];

pub const MAL_FORM_CASES: &[&str] = &[
    "status=reading&is_rereading=false&score=7.5&num_chapters_read=4&start_date=2020-03-01&finish_date=",
    "client_id=3fda277931a4f9bc01fa4a715ce8b91d&code=auth+code%2F%C3%A9&code_verifier=verifier-_&grant_type=authorization_code",
];

pub const KITSU_BODY_CASES: &[&str] = &[
    "{\"data\":{\"type\":\"libraryEntries\",\"attributes\":{\"status\":\"current\",\"progress\":4,\"private\":false},\"relationships\":{\"user\":{\"data\":{\"id\":\"42\",\"type\":\"users\"}},\"media\":{\"data\":{\"id\":123456,\"type\":\"manga\"}}}}}",
    "{\"data\":{\"type\":\"libraryEntries\",\"id\":987654,\"attributes\":{\"status\":\"current\",\"progress\":4,\"ratingTwenty\":\"15\",\"startedAt\":\"2020-03-01T09:00:00.000Z\",\"finishedAt\":null,\"private\":false}}}",
];

pub const KITSU_URLS: &[&str] = &[
    "https://kitsu.app/manga/123456",
    "https://kitsu.app/api/edge/library-entries?filter[manga_id]=123456&filter[user_id]=42&include=manga",
    "https://kitsu.app/api/edge/library-entries?filter[id]=987654&include=manga",
    "https://kitsu.app/api/edge/users?filter[self]=true",
];
pub const KITSU_FORM_CASES: &[&str] = &[
    "username=user+name%2F%C3%A9&password=p%40ss+word&grant_type=password&client_id=dd031b32d2f56c990b1425efe6c42ad847e7fe3ab46bf1299f05ecd856bdb7dd&client_secret=54d7307928f63414defd96399fc31ba847961ceaecef3a5fd93144e960c0e151",
];
