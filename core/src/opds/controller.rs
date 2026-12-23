use std::collections::HashMap;
use std::future::Future;
use std::str::FromStr;
use std::sync::Arc;

use crate::db::Database;
use axum::Router;
use axum::extract::{FromRequestParts, Path, Query, State};
use axum::http::header::{ACCEPT_LANGUAGE, AUTHORIZATION, CONTENT_TYPE, COOKIE, WWW_AUTHENTICATE};
use axum::http::request::Parts;
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;

use crate::config::ServerConfig;
use crate::db;
use crate::download::DownloadConfig;
use crate::graphql::api_track::koreader_runtime::KoreaderSyncRuntime;
use crate::opds::builder::{self, BASE_URL, Session, localization, tr};
use crate::opds::dto::{OpdsMangaFilter, OpdsSearchCriteria, PrimaryFilterType};
use crate::opds::error::{OpdsError, OpdsResult};
use crate::opds::locale::Locale;
use crate::opds::strings::escape_xml;
use crate::source::SourceRegistry;
use crate::user::jwt::get_user_from_context;
use crate::user::role::{UserPermission, UserType};

const OPDS_MIME: &str = "application/xml;profile=opds-catalog;charset=UTF-8";
const OPENSEARCH_MIME: &str = "application/opensearchdescription+xml;charset=UTF-8";

#[derive(Clone)]
pub struct OpdsDeps {
    pub db: Arc<Database>,
    pub config: Arc<ServerConfig>,
    pub jwt_secret: String,
    pub download: Arc<DownloadConfig>,
    pub registry: Arc<SourceRegistry>,
    pub koreader: Arc<KoreaderSyncRuntime>,
}

fn cookie_value(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get_all(COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(key, _)| *key == name)
        .map(|(_, value)| value.to_owned())
}

async fn resolve_user(parts: &Parts, state: &OpdsDeps) -> OpdsResult<UserType> {
    if let Some(user) = parts.extensions.get::<UserType>() {
        return Ok(*user);
    }
    if let Some(resolved) = parts.extensions.get::<crate::server::ResolvedUser>() {
        return match resolved.0 {
            UserType::Visitor => Err(OpdsError::Unauthorized),
            user => Ok(user),
        };
    }
    let conn = db::connect(&state.db).await?;
    let logged_in = parts
        .extensions
        .get::<crate::server::Session>()
        .and_then(|session| session.get("logged-in"));
    let header = parts
        .headers
        .get(AUTHORIZATION)
        .and_then(|value| value.to_str().ok());
    let cookie = cookie_value(&parts.headers, "suwayomi-server-token");
    match get_user_from_context(
        &conn,
        &state.config,
        &state.jwt_secret,
        header,
        cookie.as_deref(),
        None,
        logged_in.as_deref(),
    )
    .await
    {
        UserType::Visitor => Err(OpdsError::Unauthorized),
        user => Ok(user),
    }
}

fn user_id_of(user: &UserType) -> i64 {
    match user {
        UserType::Admin { id, .. } | UserType::User { id, .. } => *id,
        UserType::Visitor => 0,
    }
}

fn include_nsfw(user: &UserType) -> bool {
    user.has_permission(UserPermission::AccessNsfw)
}

pub struct Input {
    user_id: i64,
    include_nsfw: bool,
    locale: Locale,
    params: HashMap<String, String>,
    path: HashMap<String, String>,
}

impl FromRequestParts<OpdsDeps> for Input {
    type Rejection = OpdsError;

    async fn from_request_parts(
        parts: &mut Parts,
        state: &OpdsDeps,
    ) -> Result<Self, Self::Rejection> {
        let user = resolve_user(parts, state).await?;
        let params = Query::<HashMap<String, String>>::from_request_parts(parts, state)
            .await
            .map_or_else(|_| HashMap::new(), |Query(values)| values);
        let path = Path::<HashMap<String, String>>::from_request_parts(parts, state)
            .await
            .map_or_else(|_| HashMap::new(), |Path(values)| values);
        let accept = parts
            .headers
            .get(ACCEPT_LANGUAGE)
            .and_then(|value| value.to_str().ok());
        let locale = localization()?
            .ctx_to_locale(params.get("lang").map(String::as_str), accept)
            .map_err(|error| OpdsError::Internal(error.to_string()))?;
        Ok(Self {
            user_id: user_id_of(&user),
            include_nsfw: include_nsfw(&user),
            locale,
            params,
            path,
        })
    }
}

impl Input {
    fn param(&self, key: &str) -> Option<&str> {
        self.params.get(key).map(String::as_str)
    }

    fn page(&self) -> i64 {
        self.params
            .get("pageNumber")
            .and_then(|value| value.parse().ok())
            .unwrap_or(1)
    }

    fn id<T: FromStr>(&self, key: &str) -> OpdsResult<T> {
        self.path
            .get(key)
            .and_then(|value| value.parse().ok())
            .ok_or(OpdsError::NotFound)
    }

    fn path_text(&self, key: &str) -> OpdsResult<String> {
        self.path.get(key).cloned().ok_or(OpdsError::NotFound)
    }

    async fn session(&self, deps: &OpdsDeps) -> OpdsResult<Session> {
        Session::open(deps, self.user_id, self.locale.clone()).await
    }

    fn criteria(&self, base: OpdsMangaFilter) -> OpdsMangaFilter {
        OpdsMangaFilter {
            sort: self.param("sort").map(str::to_owned),
            filter: self.param("filter").map(str::to_owned),
            ..base
        }
    }

    fn search_criteria(&self) -> Option<OpdsSearchCriteria> {
        let query = self.param("query");
        let author = self.param("author");
        let title = self.param("title");
        (query.is_some() || author.is_some() || title.is_some()).then(|| OpdsSearchCriteria {
            query: query.map(str::to_owned),
            author: author.map(str::to_owned),
            title: title.map(str::to_owned),
        })
    }
}

impl IntoResponse for OpdsError {
    fn into_response(self) -> Response {
        match self {
            Self::Unauthorized => (
                StatusCode::UNAUTHORIZED,
                [(WWW_AUTHENTICATE, "Basic")],
                "Unauthorized",
            )
                .into_response(),
            Self::Forbidden => (StatusCode::FORBIDDEN, "Forbidden").into_response(),
            Self::NotFound => {
                (StatusCode::NOT_FOUND, [(CONTENT_TYPE, "text/plain")], "").into_response()
            }
            Self::Db(_) | Self::Internal(_) => (
                StatusCode::INTERNAL_SERVER_ERROR,
                [(CONTENT_TYPE, "text/plain")],
                "Server Error",
            )
                .into_response(),
        }
    }
}

async fn feed(result: impl Future<Output = OpdsResult<String>>) -> Response {
    match result.await {
        Ok(xml) => ([(CONTENT_TYPE, OPDS_MIME)], xml).into_response(),
        Err(error) => error.into_response(),
    }
}

async fn not_found() -> Response {
    (
        StatusCode::NOT_FOUND,
        [(CONTENT_TYPE, "text/plain")],
        "Not Found",
    )
        .into_response()
}

fn search_description(locale: &Locale) -> OpdsResult<String> {
    let short_name = tr("opds_search_shortname", locale)?;
    let description = tr("opds_search_description", locale)?;
    Ok(format!(
        "<OpenSearchDescription xmlns=\"http://a9.com/-/spec/opensearch/1.1/\"\n    xmlns:atom=\"http://www.w3.org/2005/Atom\">\n    <ShortName>Suwayomi</ShortName>\n    <LongName>{}</LongName>\n    <Description>{}</Description>\n    <InputEncoding>UTF-8</InputEncoding>\n    <OutputEncoding>UTF-8</OutputEncoding>\n    <Url type=\"{}\"\n        rel=\"results\"\n        template=\"{BASE_URL}/library/series?query={{searchTerms}}&amp;lang={}\"/>\n</OpenSearchDescription>",
        escape_xml(&short_name),
        escape_xml(&description),
        crate::opds::constants::TYPE_ATOM_XML_FEED_ACQUISITION,
        locale.language_tag(),
    ))
}

async fn search_description_handler(input: Input) -> Response {
    match search_description(&input.locale) {
        Ok(xml) => ([(CONTENT_TYPE, OPENSEARCH_MIME)], xml).into_response(),
        Err(error) => error.into_response(),
    }
}

async fn root_handler(State(deps): State<OpdsDeps>, input: Input) -> Response {
    feed(async move {
        let session = input.session(&deps).await?;
        builder::root_feed(&session)
    })
    .await
}

async fn history_handler(State(deps): State<OpdsDeps>, input: Input) -> Response {
    feed(async move {
        let session = input.session(&deps).await?;
        builder::history_feed(&session, input.page()).await
    })
    .await
}

async fn library_updates_handler(State(deps): State<OpdsDeps>, input: Input) -> Response {
    feed(async move {
        let session = input.session(&deps).await?;
        builder::library_updates_feed(&session, input.page()).await
    })
    .await
}

async fn series_handler(State(deps): State<OpdsDeps>, input: Input) -> Response {
    feed(async move {
        let session = input.session(&deps).await?;
        if let Some(criteria) = input.search_criteria() {
            builder::search_feed(&session, &criteria, input.page()).await
        } else {
            let criteria = OpdsMangaFilter::from_query(
                |key| input.param(key).map(str::to_owned),
                PrimaryFilterType::None,
            );
            builder::library_feed(&session, &criteria, false, input.page()).await
        }
    })
    .await
}

async fn explore_sources_handler(State(deps): State<OpdsDeps>, input: Input) -> Response {
    feed(async move {
        let session = input.session(&deps).await?;
        builder::explore_sources_feed(&session, input.page(), input.include_nsfw).await
    })
    .await
}

async fn explore_source_handler(State(deps): State<OpdsDeps>, input: Input) -> Response {
    feed(async move {
        let source_id: i64 = input.id("sourceId")?;
        let sort = input.param("sort").unwrap_or("popular").to_owned();
        let session = input.session(&deps).await?;
        builder::explore_source_feed(&session, source_id, input.page(), &sort, true).await
    })
    .await
}

async fn library_sources_handler(State(deps): State<OpdsDeps>, input: Input) -> Response {
    feed(async move {
        let session = input.session(&deps).await?;
        builder::library_sources_feed(&session, input.page()).await
    })
    .await
}

async fn categories_handler(State(deps): State<OpdsDeps>, input: Input) -> Response {
    feed(async move {
        let session = input.session(&deps).await?;
        builder::categories_feed(&session, input.page()).await
    })
    .await
}

async fn genres_handler(State(deps): State<OpdsDeps>, input: Input) -> Response {
    feed(async move {
        let session = input.session(&deps).await?;
        builder::genres_feed(&session, input.page()).await
    })
    .await
}

async fn statuses_handler(State(deps): State<OpdsDeps>, input: Input) -> Response {
    feed(async move {
        let session = input.session(&deps).await?;
        builder::statuses_feed(&session, input.page()).await
    })
    .await
}

async fn languages_handler(State(deps): State<OpdsDeps>, input: Input) -> Response {
    feed(async move {
        let session = input.session(&deps).await?;
        builder::languages_feed(&session, input.page()).await
    })
    .await
}

async fn library_source_handler(State(deps): State<OpdsDeps>, input: Input) -> Response {
    feed(async move {
        let source_id: i64 = input.id("sourceId")?;
        let criteria = input.criteria(OpdsMangaFilter {
            source_id: Some(source_id),
            primary_filter: PrimaryFilterType::Source,
            ..OpdsMangaFilter::default()
        });
        let session = input.session(&deps).await?;
        builder::library_feed(&session, &criteria, false, input.page()).await
    })
    .await
}

async fn category_handler(State(deps): State<OpdsDeps>, input: Input) -> Response {
    feed(async move {
        let category_id: i32 = input.id("categoryId")?;
        let criteria = input.criteria(OpdsMangaFilter {
            category_id: Some(category_id),
            primary_filter: PrimaryFilterType::Category,
            ..OpdsMangaFilter::default()
        });
        let session = input.session(&deps).await?;
        builder::library_feed(&session, &criteria, false, input.page()).await
    })
    .await
}

async fn genre_handler(State(deps): State<OpdsDeps>, input: Input) -> Response {
    feed(async move {
        let genre = input.path_text("genre")?;
        let criteria = input.criteria(OpdsMangaFilter {
            genre: Some(genre),
            primary_filter: PrimaryFilterType::Genre,
            ..OpdsMangaFilter::default()
        });
        let session = input.session(&deps).await?;
        builder::library_feed(&session, &criteria, false, input.page()).await
    })
    .await
}

async fn status_handler(State(deps): State<OpdsDeps>, input: Input) -> Response {
    feed(async move {
        let status_id: i32 = input.id("statusId")?;
        let criteria = input.criteria(OpdsMangaFilter {
            status_id: Some(status_id),
            primary_filter: PrimaryFilterType::Status,
            ..OpdsMangaFilter::default()
        });
        let session = input.session(&deps).await?;
        builder::library_feed(&session, &criteria, false, input.page()).await
    })
    .await
}

async fn language_handler(State(deps): State<OpdsDeps>, input: Input) -> Response {
    feed(async move {
        let lang_code = input.path_text("langCode")?;
        let criteria = input.criteria(OpdsMangaFilter {
            lang_code: Some(lang_code),
            primary_filter: PrimaryFilterType::Language,
            ..OpdsMangaFilter::default()
        });
        let session = input.session(&deps).await?;
        builder::library_feed(&session, &criteria, false, input.page()).await
    })
    .await
}

async fn series_chapters_handler(State(deps): State<OpdsDeps>, input: Input) -> Response {
    feed(async move {
        let manga_id: i32 = input.id("seriesId")?;
        let session = input.session(&deps).await?;
        builder::series_chapters_feed(
            &session,
            manga_id,
            input.page(),
            input.param("sort"),
            input.param("filter"),
        )
        .await
    })
    .await
}

async fn chapter_metadata_handler(State(deps): State<OpdsDeps>, input: Input) -> Response {
    feed(async move {
        let manga_id: i32 = input.id("seriesId")?;
        let chapter_index: i32 = input.id("chapterIndex")?;
        let session = input.session(&deps).await?;
        builder::chapter_metadata_feed(&session, manga_id, chapter_index).await
    })
    .await
}

pub fn opds_router(deps: OpdsDeps) -> Router {
    Router::new()
        .route("/", get(root_handler))
        .route("/search", get(search_description_handler))
        .route("/history", get(history_handler))
        .route("/library-updates", get(library_updates_handler))
        .route("/explore", get(explore_sources_handler))
        .route("/explore/source/{sourceId}", get(explore_source_handler))
        .route("/library/series", get(series_handler))
        .route("/library/sources", get(library_sources_handler))
        .route("/library/categories", get(categories_handler))
        .route("/library/genres", get(genres_handler))
        .route("/library/statuses", get(statuses_handler))
        .route("/library/languages", get(languages_handler))
        .route("/source/{sourceId}", get(library_source_handler))
        .route("/category/{categoryId}", get(category_handler))
        .route("/genre/{genre}", get(genre_handler))
        .route("/status/{statusId}", get(status_handler))
        .route("/language/{langCode}", get(language_handler))
        .route("/series/{seriesId}/chapters", get(series_chapters_handler))
        .route(
            "/series/{seriesId}/chapter/{chapterIndex}/metadata",
            get(chapter_metadata_handler),
        )
        .fallback(not_found)
        .method_not_allowed_fallback(not_found)
        .with_state(deps)
}
