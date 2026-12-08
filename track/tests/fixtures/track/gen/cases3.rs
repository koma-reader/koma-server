pub const USER_LIST_CASES: &[(&str, i32, &[&str])] = &[
    ("{\"data\":{\"Page\":{\"mediaList\":[\n{\"id\":555,\"status\":\"CURRENT\",\"scoreRaw\":85,\"progress\":3,\"private\":true,\n\"startedAt\":{\"year\":2021,\"month\":2,\"day\":3},\"completedAt\":{\"year\":null,\"month\":null,\"day\":null},\n\"media\":{\"id\":1,\"title\":{\"userPreferred\":\"Tit\\u00e9 \u{1f600}\"},\"coverImage\":{\"large\":\"http://c/1\"},\n\"description\":\"A &amp; B<br>C\",\"format\":\"MANGA\",\"status\":\"RELEASING\",\"startDate\":{\"year\":2020,\"month\":5,\"day\":17},\n\"chapters\":12,\"averageScore\":75,\"staff\":{\"edges\":[]}}}\n]}}}", 32400, &[
        "N|I0|I2|L1|L555|Tit\u{e9} \u{1f600}|D4008000000000000|I12|D4055400000000000|I1|L1612278000000|L0||Btrue",
    ]),
];

pub const KITSU_ALGOLIA_CASES: &[(&str, i32, &[&str])] = &[
    ("{\"hits\":[\n{\"id\":9,\"canonicalTitle\":\"K\",\"chapterCount\":3,\"subtype\":\"manga\",\"posterImage\":{\"original\":\"http://p\"},\n\"synopsis\":\"s\",\"averageRating\":8.5,\"startDate\":1583020800,\"endDate\":null},\n{\"id\":10,\"canonicalTitle\":\"N\",\"chapterCount\":1,\"subtype\":\"novel\",\"posterImage\":null,\"synopsis\":null,\n\"averageRating\":null,\"startDate\":null,\"endDate\":null},\n{\"id\":11,\"canonicalTitle\":\"E\",\"chapterCount\":null,\"subtype\":null,\"posterImage\":null,\"synopsis\":null,\n\"averageRating\":9.0,\"startDate\":null,\"endDate\":1600000000}\n]}", 32400, &[
        "N|I0|I3|L9|N|K|D0|I3|D4021000000000000|I0|L0|L0|https://kitsu.app/manga/9|Bfalse|||http://p|s|Publishing|manga|2020-03-01",
        "N|I0|I3|L11|N|E|D0|I0|D4022000000000000|I0|L0|L0|https://kitsu.app/manga/11|Bfalse|||||Finished||",
    ]),
];

pub const KITSU_LIST_CASES: &[(&str, i32, &[&str])] = &[
    ("{\"data\":[{\"id\":700,\"attributes\":{\"status\":\"completed\",\"startedAt\":\"2020-03-01T09:00:00.000Z\",\n\"finishedAt\":null,\"ratingTwenty\":17,\"progress\":9,\"private\":true}}],\n\"included\":[{\"id\":88,\"attributes\":{\"canonicalTitle\":\"KL\",\"chapterCount\":10,\"mangaType\":\"manga\",\n\"posterImage\":{\"original\":\"http://kp\"},\"synopsis\":\"ks\",\"startDate\":\"2020-01-01\",\"status\":\"current\"}}]}", 32400, &[
        "N|I0|I3|L88|L700|KL|D4022000000000000|I10|D4021000000000000|I2|L1583020800000|L0|https://kitsu.app/manga/88|Btrue",
    ]),
];

pub const MAL_DETAILS_CASES: &[(&str, i32, &[&str])] = &[
    ("{\"id\":77,\"title\":\"MAL \u{1f600}\",\"synopsis\":\"S\",\"num_chapters\":5,\"mean\":7.25,\n\"main_picture\":{\"large\":\"http://m\"},\"status\":\"currently_publishing\",\"media_type\":\"man\",\"start_date\":\"2020-01-02\"}", 32400, &[
        "N|I0|I1|L77|N|MAL \u{1f600}|D0|I5|D401d000000000000|I0|L0|L0|https://myanimelist.net/manga/77|Bfalse|||http://m|S|currently publishing|man|2020-01-02",
    ]),
];
