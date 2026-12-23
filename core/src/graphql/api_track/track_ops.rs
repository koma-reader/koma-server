use crate::track::{DeletableTracker, Tracker};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::db::Connection;
use async_graphql::{Error, Result};
use turso::Value as SqlValue;

use crate::graphql::types::track_type::proxy_tracker_icon_url;
use crate::graphql::types::{TrackRecordType, TrackSearchType, TrackerType};
use crate::track::manager::{TrackerKind, Trackers};
use crate::track::model::{Track, TrackSearch};

pub struct UpdateTrackParams {
    pub record_id: i32,
    pub status: Option<i32>,
    pub last_chapter_read: Option<f64>,
    pub score_string: Option<String>,
    pub start_date: Option<i64>,
    pub finish_date: Option<i64>,
    pub unbind: Option<bool>,
    pub private: Option<bool>,
}

#[must_use]
pub fn tracker_to_type(tracker: &TrackerKind, manager: &Trackers, user_id: i32) -> TrackerType {
    let is_logged_in = tracker.is_logged_in(user_id);
    let auth_url = if is_logged_in {
        None
    } else {
        tracker.auth_url()
    };
    TrackerType {
        id: tracker.id(),
        name: tracker.name().to_owned(),
        icon: proxy_tracker_icon_url(tracker.id()),
        is_logged_in,
        auth_url,
        supports_track_deletion: manager.get_deletable(tracker.id()).is_some(),
        supports_reading_dates: tracker.supports_reading_dates(),
        supports_private_tracking: tracker.supports_private_tracking(),
    }
}

pub fn record_to_track(record: &TrackRecordType) -> Track {
    Track {
        id: Some(record.id),
        manga_id: record.manga_id,
        tracker_id: record.tracker_id,
        remote_id: record.remote_id.value(),
        library_id: record
            .library_id
            .as_ref()
            .map(crate::graphql::long_as_string::LongString::value),
        title: record.title.clone(),
        last_chapter_read: record.last_chapter_read,
        total_chapters: record.total_chapters,
        score: record.score,
        status: record.status,
        started_reading_date: record.start_date.value(),
        finished_reading_date: record.finish_date.value(),
        tracking_url: record.remote_url.clone(),
        is_private: record.private,
    }
}

pub async fn fetch_track_record_by_id(
    conn: &Connection,
    user_id: i32,
    record_id: i32,
) -> Result<Option<TrackRecordType>> {
    let sql = format!(
        "SELECT {} FROM trackrecord WHERE trackrecord.id = ? AND trackrecord.user_id = ? LIMIT 1",
        TrackRecordType::SELECT_COLUMNS
    );
    let mut rows = conn
        .query(&sql, [i64::from(record_id), i64::from(user_id)])
        .await
        .map_err(|err| Error::new(err.to_string()))?;
    if let Some(row) = rows
        .next()
        .await
        .map_err(|err| Error::new(err.to_string()))?
    {
        Ok(Some(TrackRecordType::from_row(&row).map_err(Error::from)?))
    } else {
        Ok(None)
    }
}

pub async fn fetch_track_record_by_manga_tracker(
    conn: &Connection,
    user_id: i32,
    manga_id: i32,
    tracker_id: i32,
) -> Result<Option<TrackRecordType>> {
    let sql = format!(
        "SELECT {} FROM trackrecord WHERE trackrecord.manga_id = ? AND trackrecord.sync_id = ? AND trackrecord.user_id = ? LIMIT 1",
        TrackRecordType::SELECT_COLUMNS
    );
    let mut rows = conn
        .query(
            &sql,
            [
                i64::from(manga_id),
                i64::from(tracker_id),
                i64::from(user_id),
            ],
        )
        .await
        .map_err(|err| Error::new(err.to_string()))?;
    if let Some(row) = rows
        .next()
        .await
        .map_err(|err| Error::new(err.to_string()))?
    {
        Ok(Some(TrackRecordType::from_row(&row).map_err(Error::from)?))
    } else {
        Ok(None)
    }
}

pub async fn fetch_track_records_by_manga(
    conn: &Connection,
    user_id: i32,
    manga_id: i32,
) -> Result<Vec<TrackRecordType>> {
    let sql = format!(
        "SELECT {} FROM trackrecord WHERE trackrecord.manga_id = ? AND trackrecord.user_id = ?",
        TrackRecordType::SELECT_COLUMNS
    );
    let mut rows = conn
        .query(&sql, [i64::from(manga_id), i64::from(user_id)])
        .await
        .map_err(|err| Error::new(err.to_string()))?;
    let mut out = Vec::new();
    while let Some(row) = rows
        .next()
        .await
        .map_err(|err| Error::new(err.to_string()))?
    {
        out.push(TrackRecordType::from_row(&row).map_err(Error::from)?);
    }
    Ok(out)
}

pub async fn insert_track_searches(
    conn: &Connection,
    searches: &[TrackSearch],
) -> Result<Vec<TrackSearchType>> {
    if searches.is_empty() {
        return Ok(Vec::new());
    }
    crate::db::in_scope(conn, async |conn| {
        let mut out = Vec::with_capacity(searches.len());
        for item in searches {
            let mut rows = conn
                .write_query(
                    "INSERT INTO tracksearch (tracker_id, remote_id, title, total_chapters, tracking_url, cover_url, summary, publishing_status, publishing_type, start_date, library_id, last_chapter_read, status, score, started_reading_date, finished_reading_date, private) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?) ON CONFLICT(tracker_id, remote_id) DO UPDATE SET title = excluded.title, total_chapters = excluded.total_chapters, tracking_url = excluded.tracking_url, cover_url = excluded.cover_url, summary = excluded.summary, publishing_status = excluded.publishing_status, publishing_type = excluded.publishing_type, start_date = excluded.start_date, library_id = excluded.library_id, last_chapter_read = excluded.last_chapter_read, status = excluded.status, score = excluded.score, started_reading_date = excluded.started_reading_date, finished_reading_date = excluded.finished_reading_date, private = excluded.private RETURNING id, tracker_id, remote_id, library_id, title, last_chapter_read, total_chapters, tracking_url, cover_url, summary, publishing_status, publishing_type, start_date, status, score, started_reading_date, finished_reading_date, private",
                    vec![
                        SqlValue::Integer(i64::from(item.tracker_id)),
                        SqlValue::Integer(item.remote_id),
                        SqlValue::Text(item.title.to_string()),
                        SqlValue::Integer(i64::from(item.total_chapters)),
                        SqlValue::Text(item.tracking_url.to_string()),
                        SqlValue::Text(item.cover_url.to_string()),
                        SqlValue::Text(item.summary.to_string()),
                        SqlValue::Text(item.publishing_status.to_string()),
                        SqlValue::Text(item.publishing_type.to_string()),
                        SqlValue::Text(item.start_date.to_string()),
                        item.library_id.map_or(SqlValue::Null, SqlValue::Integer),
                        SqlValue::Real(item.last_chapter_read),
                        SqlValue::Integer(i64::from(item.status)),
                        SqlValue::Real(item.score),
                        SqlValue::Integer(item.started_reading_date),
                        SqlValue::Integer(item.finished_reading_date),
                        SqlValue::Integer(i64::from(item.is_private)),
                    ],
                )
                .await
                .map_err(crate::graphql::Error::from)?;
            if let Some(row) = rows.next().await.map_err(crate::graphql::Error::from)? {
                out.push(TrackSearchType::from_row(&row)?);
            }
        }
        Ok::<_, crate::graphql::Error>(out)
    })
    .await
    .map_err(Error::from)
}

async fn insert_track_record(conn: &Connection, user_id: i32, track: &Track) -> Result<i32> {
    let mut rows = conn
        .write_query(
            "INSERT INTO trackrecord (manga_id, sync_id, remote_id, library_id, title, last_chapter_read, total_chapters, status, score, remote_url, start_date, finish_date, private, user_id) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?) RETURNING id",
            vec![
                SqlValue::Integer(i64::from(track.manga_id)),
                SqlValue::Integer(i64::from(track.tracker_id)),
                SqlValue::Integer(track.remote_id),
                track.library_id.map_or(SqlValue::Null, SqlValue::Integer),
                SqlValue::Text(track.title.clone()),
                SqlValue::Real(track.last_chapter_read),
                SqlValue::Integer(i64::from(track.total_chapters)),
                SqlValue::Integer(i64::from(track.status)),
                SqlValue::Real(track.score),
                SqlValue::Text(track.tracking_url.clone()),
                SqlValue::Integer(track.started_reading_date),
                SqlValue::Integer(track.finished_reading_date),
                SqlValue::Integer(i64::from(track.is_private)),
                SqlValue::Integer(i64::from(user_id)),
            ],
        )
        .await
        .map_err(|err| Error::new(err.to_string()))?;
    let row = rows
        .next()
        .await
        .map_err(|err| Error::new(err.to_string()))?
        .ok_or_else(|| Error::new("Failed to insert track record"))?;
    let id = row
        .get::<i64>(0)
        .map_err(|err| Error::new(err.to_string()))?;
    i32::try_from(id).map_err(|err| Error::new(err.to_string()))
}

async fn update_track_record(conn: &Connection, user_id: i32, track: &Track) -> Result<i32> {
    let id = track
        .id
        .ok_or_else(|| Error::new("Missing track record id"))?;
    conn.execute(
        "UPDATE trackrecord SET remote_id = ?, library_id = ?, title = ?, last_chapter_read = ?, total_chapters = ?, status = ?, score = ?, remote_url = ?, start_date = ?, finish_date = ?, private = ? WHERE id = ? AND user_id = ?",
        vec![
            SqlValue::Integer(track.remote_id),
            track.library_id.map_or(SqlValue::Null, SqlValue::Integer),
            SqlValue::Text(track.title.clone()),
            SqlValue::Real(track.last_chapter_read),
            SqlValue::Integer(i64::from(track.total_chapters)),
            SqlValue::Integer(i64::from(track.status)),
            SqlValue::Real(track.score),
            SqlValue::Text(track.tracking_url.clone()),
            SqlValue::Integer(track.started_reading_date),
            SqlValue::Integer(track.finished_reading_date),
            SqlValue::Integer(i64::from(track.is_private)),
            SqlValue::Integer(i64::from(id)),
            SqlValue::Integer(i64::from(user_id)),
        ],
    )
    .await
    .map_err(|err| Error::new(err.to_string()))?;
    Ok(id)
}

pub async fn upsert_track_record(
    conn: &Connection,
    user_id: i32,
    track: &mut Track,
) -> Result<i32> {
    if let Some(existing) =
        fetch_track_record_by_manga_tracker(conn, user_id, track.manga_id, track.tracker_id).await?
    {
        track.id = Some(existing.id);
        update_track_record(conn, user_id, track).await
    } else {
        let id = insert_track_record(conn, user_id, track).await?;
        track.id = Some(id);
        Ok(id)
    }
}

async fn query_max_read_chapter_number(
    conn: &Connection,
    user_id: i32,
    manga_id: i32,
) -> Result<Option<f64>> {
    let mut rows = conn
        .query(
            "SELECT chapter.chapter_number FROM chapter LEFT JOIN chapteruser ON chapteruser.chapter = chapter.id AND chapteruser.user_id = ? WHERE chapter.manga = ? AND chapteruser.read = 1 ORDER BY chapter.chapter_number DESC LIMIT 1",
            [i64::from(user_id), i64::from(manga_id)],
        )
        .await
        .map_err(|err| Error::new(err.to_string()))?;
    if let Some(row) = rows
        .next()
        .await
        .map_err(|err| Error::new(err.to_string()))?
    {
        let num = row
            .get::<f64>(0)
            .map_err(|err| Error::new(err.to_string()))?;
        Ok(Some(num))
    } else {
        Ok(None)
    }
}

async fn query_oldest_read_at(
    conn: &Connection,
    user_id: i32,
    manga_id: i32,
) -> Result<Option<i64>> {
    let mut rows = conn
        .query(
            "SELECT chapteruser.last_read_at FROM chapter LEFT JOIN chapteruser ON chapteruser.chapter = chapter.id AND chapteruser.user_id = ? WHERE chapter.manga = ? AND chapteruser.read = 1 ORDER BY chapteruser.last_read_at ASC LIMIT 1",
            [i64::from(user_id), i64::from(manga_id)],
        )
        .await
        .map_err(|err| Error::new(err.to_string()))?;
    if let Some(row) = rows
        .next()
        .await
        .map_err(|err| Error::new(err.to_string()))?
    {
        let ts = row
            .get::<i64>(0)
            .map_err(|err| Error::new(err.to_string()))?;
        Ok(Some(ts))
    } else {
        Ok(None)
    }
}

async fn find_track_for_bind(
    conn: &Connection,
    user_id: i32,
    manga_id: i32,
    tracker_id: i32,
    remote_id: i64,
    private: bool,
) -> Result<Track> {
    let search_sql = format!(
        "SELECT {} FROM tracksearch WHERE tracksearch.tracker_id = ? AND tracksearch.remote_id = ? LIMIT 1",
        TrackSearchType::SELECT_COLUMNS
    );
    let mut rows = conn
        .query(&search_sql, [i64::from(tracker_id), remote_id])
        .await
        .map_err(|err| Error::new(err.to_string()))?;
    if let Some(row) = rows
        .next()
        .await
        .map_err(|err| Error::new(err.to_string()))?
    {
        let search = TrackSearchType::from_row(&row).map_err(Error::from)?;
        let mut track = Track::create(search.tracker_id);
        track.manga_id = manga_id;
        track.remote_id = search.remote_id.value();
        track.title = search.title;
        track.total_chapters = search.total_chapters;
        track.tracking_url = search.tracking_url;
        track.is_private = private;
        return Ok(track);
    }

    let rec_sql = format!(
        "SELECT {} FROM trackrecord WHERE trackrecord.sync_id = ? AND trackrecord.remote_id = ? AND trackrecord.user_id = ? LIMIT 1",
        TrackRecordType::SELECT_COLUMNS
    );
    let mut rec_rows = conn
        .query(
            &rec_sql,
            [i64::from(tracker_id), remote_id, i64::from(user_id)],
        )
        .await
        .map_err(|err| Error::new(err.to_string()))?;
    let row = rec_rows
        .next()
        .await
        .map_err(|err| Error::new(err.to_string()))?
        .ok_or_else(|| Error::new("Track search or record not found"))?;
    let record = TrackRecordType::from_row(&row).map_err(Error::from)?;
    let mut track = record_to_track(&record);
    track.manga_id = manga_id;
    track.is_private = private;
    Ok(track)
}

pub async fn bind(
    conn: &Connection,
    manager: &Trackers,
    user_id: i32,
    manga_id: i32,
    tracker_id: i32,
    remote_id: i64,
    private: bool,
) -> Result<()> {
    let mut track =
        find_track_for_bind(conn, user_id, manga_id, tracker_id, remote_id, private).await?;
    let tracker = manager
        .get_tracker(tracker_id)
        .ok_or_else(|| Error::new("Tracker not found"))?;
    let chapter_number = query_max_read_chapter_number(conn, user_id, manga_id).await?;
    let has_read_chapters = chapter_number.is_some();
    tracker
        .bind(user_id, &mut track, has_read_chapters)
        .await
        .map_err(|err| Error::new(err.to_string()))?;
    let record_id = upsert_track_record(conn, user_id, &mut track).await?;

    let last_chapter_read =
        chapter_number.filter(|&num| num > 0.0 && num > track.last_chapter_read);
    let start_date = if track.started_reading_date <= 0 {
        query_oldest_read_at(conn, user_id, manga_id)
            .await?
            .map(|ts| ts.saturating_mul(1000))
    } else {
        None
    };

    if last_chapter_read.is_some() || start_date.is_some() {
        update(
            conn,
            manager,
            user_id,
            UpdateTrackParams {
                record_id,
                status: None,
                last_chapter_read,
                score_string: None,
                start_date,
                finish_date: None,
                unbind: None,
                private: None,
            },
        )
        .await?;
    }
    Ok(())
}

pub async fn bind_track_record(
    conn: &Connection,
    user_id: i32,
    manga_id: i32,
    track_record_id: i32,
) -> Result<i32> {
    let track_record = fetch_track_record_by_id(conn, user_id, track_record_id)
        .await?
        .ok_or_else(|| Error::new("Track record not found"))?;
    if track_record.manga_id == manga_id {
        return Ok(track_record_id);
    }
    let existing =
        fetch_track_record_by_manga_tracker(conn, user_id, manga_id, track_record.tracker_id)
            .await?;
    let mut track = record_to_track(&track_record);
    track.manga_id = manga_id;
    if let Some(existing_rec) = existing {
        track.id = Some(existing_rec.id);
        update_track_record(conn, user_id, &track).await
    } else {
        track.id = None;
        insert_track_record(conn, user_id, &track).await
    }
}

pub async fn refresh(
    conn: &Connection,
    manager: &Trackers,
    user_id: i32,
    record_id: i32,
) -> Result<()> {
    let record = fetch_track_record_by_id(conn, user_id, record_id)
        .await?
        .ok_or_else(|| Error::new("Track record not found"))?;
    let tracker = manager
        .get_tracker(record.tracker_id)
        .ok_or_else(|| Error::new("Tracker not found"))?;
    let mut track = record_to_track(&record);
    tracker
        .refresh(user_id, &mut track)
        .await
        .map_err(|err| Error::new(err.to_string()))?;
    upsert_track_record(conn, user_id, &mut track).await?;
    Ok(())
}

pub async fn unbind(
    conn: &Connection,
    manager: &Trackers,
    user_id: i32,
    record_id: i32,
    delete_remote_track: Option<bool>,
) -> Result<()> {
    let record = fetch_track_record_by_id(conn, user_id, record_id)
        .await?
        .ok_or_else(|| Error::new("Track record not found"))?;
    if delete_remote_track == Some(true)
        && let Some(deletable) = manager.get_deletable(record.tracker_id)
    {
        let track = record_to_track(&record);
        deletable
            .delete(user_id, &track)
            .await
            .map_err(|err| Error::new(err.to_string()))?;
    }
    conn.execute(
        "DELETE FROM trackrecord WHERE id = ? AND user_id = ?",
        [i64::from(record_id), i64::from(user_id)],
    )
    .await
    .map_err(|err| Error::new(err.to_string()))?;
    Ok(())
}

fn current_time_millis() -> i64 {
    let duration = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    i64::try_from(duration.as_millis()).unwrap_or(i64::MAX)
}

pub async fn update(
    conn: &Connection,
    manager: &Trackers,
    user_id: i32,
    params: UpdateTrackParams,
) -> Result<()> {
    if params.unbind == Some(true) {
        return unbind(conn, manager, user_id, params.record_id, Some(false)).await;
    }
    let record = fetch_track_record_by_id(conn, user_id, params.record_id)
        .await?
        .ok_or_else(|| Error::new("Track record not found"))?;
    let tracker = manager
        .get_tracker(record.tracker_id)
        .ok_or_else(|| Error::new("Tracker not found"))?;
    let mut track = record_to_track(&record);

    if let Some(status) = params.status {
        track.status = status;
        if status == tracker.completion_status() && track.total_chapters != 0 {
            track.last_chapter_read = f64::from(track.total_chapters);
        }
    }
    if let Some(last_chapter_read) = params.last_chapter_read {
        if track.last_chapter_read == 0.0
            && track.last_chapter_read < last_chapter_read
            && track.status != tracker.rereading_status()
        {
            track.status = tracker.reading_status();
        }
        track.last_chapter_read = last_chapter_read;
        #[expect(
            clippy::cast_possible_truncation,
            reason = "Matches Kotlin Double.toInt() comparison"
        )]
        let truncated = last_chapter_read as i32;
        if track.total_chapters != 0 && truncated == track.total_chapters {
            track.status = tracker.completion_status();
            track.finished_reading_date = current_time_millis();
        }
    }
    if let Some(score_string) = params.score_string {
        let scores = tracker
            .score_list(user_id)
            .map_err(|err| Error::new(err.to_string()))?;
        let index = scores
            .iter()
            .position(|item| item == &score_string)
            .and_then(|pos| i32::try_from(pos).ok())
            .unwrap_or(-1);
        track.score = tracker
            .index_to_score(user_id, index)
            .map_err(|err| Error::new(err.to_string()))?;
    }
    if let Some(start_date) = params.start_date {
        track.started_reading_date = start_date;
    }
    if let Some(finish_date) = params.finish_date {
        track.finished_reading_date = finish_date;
    }
    if let Some(private) = params.private {
        track.is_private = private;
    }

    tracker
        .update(user_id, &mut track, false)
        .await
        .map_err(|err| Error::new(err.to_string()))?;
    upsert_track_record(conn, user_id, &mut track).await?;
    Ok(())
}

pub async fn track_chapter(
    conn: &Connection,
    manager: &Trackers,
    user_id: i32,
    manga_id: i32,
) -> Result<()> {
    let Some(chapter_number) = query_max_read_chapter_number(conn, user_id, manga_id).await? else {
        return Ok(());
    };
    if chapter_number <= 0.0 {
        return Ok(());
    }
    let records = fetch_track_records_by_manga(conn, user_id, manga_id).await?;
    let mut logged_in = Vec::new();
    for record in records {
        let Some(tracker) = manager.get_tracker(record.tracker_id) else {
            continue;
        };
        let mut track = record_to_track(&record);
        if (record.last_chapter_read - chapter_number).abs() < f64::EPSILON {
            continue;
        }
        if !tracker.is_logged_in(user_id) {
            let _ = upsert_track_record(conn, user_id, &mut track).await;
            continue;
        }
        logged_in.push((tracker, track));
    }
    if logged_in.is_empty() {
        return Ok(());
    }
    let mut set = tokio::task::JoinSet::new();
    for (tracker, mut track) in logged_in {
        set.spawn(async move {
            if tracker.refresh(user_id, &mut track).await.is_err() {
                return None;
            }
            if chapter_number > track.last_chapter_read {
                let refreshed = track.clone();
                track.last_chapter_read = chapter_number;
                if tracker.update(user_id, &mut track, true).await.is_ok() {
                    return Some(track);
                }
                return Some(refreshed);
            }
            Some(track)
        });
    }
    while let Some(joined) = set.join_next().await {
        if let Ok(Some(mut track)) = joined {
            let _ = upsert_track_record(conn, user_id, &mut track).await;
        }
    }
    Ok(())
}
