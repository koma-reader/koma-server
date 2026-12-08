#[derive(Debug, Clone)]
pub struct Track {
    pub id: Option<i32>,
    pub manga_id: i32,
    pub tracker_id: i32,
    pub remote_id: i64,
    pub library_id: Option<i64>,
    pub title: String,
    pub last_chapter_read: f64,
    pub total_chapters: i32,
    pub score: f64,
    pub status: i32,
    pub started_reading_date: i64,
    pub finished_reading_date: i64,
    pub tracking_url: String,
    pub is_private: bool,
}

impl Default for Track {
    fn default() -> Self {
        Self {
            id: None,
            manga_id: 0,
            tracker_id: 0,
            remote_id: 0,
            library_id: None,
            title: String::new(),
            last_chapter_read: 0.0,
            total_chapters: 0,
            score: 0.0,
            status: 0,
            started_reading_date: 0,
            finished_reading_date: 0,
            tracking_url: String::new(),
            is_private: false,
        }
    }
}

impl Track {
    #[must_use]
    pub fn create(tracker_id: i32) -> Self {
        Self {
            tracker_id,
            ..Self::default()
        }
    }

    pub fn copy_personal_from(&mut self, other: &Self, copy_remote_private: bool) {
        self.last_chapter_read = other.last_chapter_read;
        self.score = other.score;
        self.status = other.status;
        self.started_reading_date = other.started_reading_date;
        self.finished_reading_date = other.finished_reading_date;
        if copy_remote_private {
            self.is_private = other.is_private;
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct TrackSearch {
    pub id: Option<i32>,
    pub manga_id: i32,
    pub tracker_id: i32,
    pub remote_id: i64,
    pub library_id: Option<i64>,
    pub title: Box<str>,
    pub last_chapter_read: f64,
    pub total_chapters: i32,
    pub score: f64,
    pub status: i32,
    pub started_reading_date: i64,
    pub finished_reading_date: i64,
    pub tracking_url: Box<str>,
    pub is_private: bool,
    pub authors: Box<[String]>,
    pub artists: Box<[String]>,
    pub cover_url: Box<str>,
    pub summary: Box<str>,
    pub publishing_status: Box<str>,
    pub publishing_type: Box<str>,
    pub start_date: Box<str>,
}

impl TrackSearch {
    #[must_use]
    pub fn create(tracker_id: i32) -> Self {
        Self {
            tracker_id,
            ..Self::default()
        }
    }
}

impl PartialEq for TrackSearch {
    fn eq(&self, other: &Self) -> bool {
        self.manga_id == other.manga_id
            && self.tracker_id == other.tracker_id
            && self.remote_id == other.remote_id
    }
}
