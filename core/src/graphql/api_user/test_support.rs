use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use crate::db::Database;
use async_graphql::futures_util::stream::{self, BoxStream};
use async_graphql::{Request, Schema};
use async_trait::async_trait;
use axum::Router;
use axum::http::StatusCode;
use axum::routing::get;
use serde_json::Value;
use tokio::sync::watch;

use crate::config::ServerConfig;
use crate::db;
use crate::graphql::auth::{UserPermission, UserRole, UserType as AuthUser};
use crate::graphql::context::{GraphQLContext, attach_request_data};
use crate::graphql::cursor::Cursor;
use crate::graphql::duration::Duration as GqlDuration;
use crate::graphql::long_as_string::LongString;
use crate::graphql::node_list::PageInfo;
use crate::graphql::order_by::SortOrder;
use crate::webui::{
    self, AboutWebUi, UpdateState, WebUiChannel, WebUiFlavor, WebUiUpdateInfo, WebUiUpdateStatus,
};

use super::info_webui::WebUiControl;
use super::{UserMutation, UserQuery, UserSubscription};

pub type TestSchema = Schema<UserQuery, UserMutation, UserSubscription>;

pub fn schema() -> TestSchema {
    Schema::build(
        UserQuery::default(),
        UserMutation::default(),
        UserSubscription::default(),
    )
    .register_output_type::<Cursor>()
    .register_output_type::<LongString>()
    .register_output_type::<GqlDuration>()
    .register_output_type::<PageInfo>()
    .register_input_type::<SortOrder>()
    .register_input_type::<UserPermission>()
    .register_input_type::<UserRole>()
    .finish()
}

pub async fn database() -> Arc<Database> {
    Arc::new(db::open(":memory:").await.unwrap())
}

pub fn admin() -> AuthUser {
    AuthUser::Admin {
        id: 1,
        roles: vec![UserRole::Admin],
    }
}

pub fn visitor() -> AuthUser {
    AuthUser::Visitor
}

pub fn user_with(id: i32, permissions: Vec<UserPermission>) -> AuthUser {
    AuthUser::User {
        id,
        permissions,
        roles: vec![UserRole::User],
    }
}

pub fn request(database: &Arc<Database>, user: AuthUser, query: &str) -> Request {
    attach_request_data(
        Request::new(query),
        GraphQLContext::new(Arc::clone(database), user),
    )
}

pub async fn run(schema: &TestSchema, request: Request) -> Value {
    serde_json::to_value(schema.execute(request).await).unwrap()
}

pub fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("suwayomi-api-user-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

pub fn config(dir: &Path) -> Arc<ServerConfig> {
    Arc::new(ServerConfig::open(dir, HashMap::new()).unwrap())
}

pub async fn serve_release(status: StatusCode, body: &'static str) -> String {
    let app = Router::new().route("/release", get(move || async move { (status, body) }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    format!("http://{addr}/release")
}

pub struct FakeWebUi {
    status: watch::Sender<WebUiUpdateStatus>,
    about: Option<AboutWebUi>,
    update: Option<(String, bool)>,
    pub downloads: Mutex<Vec<String>>,
}

impl FakeWebUi {
    pub fn new(
        state: UpdateState,
        about: Option<AboutWebUi>,
        update: Option<(String, bool)>,
    ) -> Arc<Self> {
        let initial = WebUiUpdateStatus {
            info: WebUiUpdateInfo {
                channel: WebUiChannel::Stable,
                tag: "r3518".to_owned(),
            },
            state,
            progress: 0,
        };
        Arc::new(Self {
            status: watch::channel(initial).0,
            about,
            update,
            downloads: Mutex::new(Vec::new()),
        })
    }
}

#[async_trait]
impl WebUiControl for FakeWebUi {
    fn flavor(&self) -> WebUiFlavor {
        WebUiFlavor::Webui
    }

    fn channel(&self) -> WebUiChannel {
        WebUiChannel::Stable
    }

    fn about(&self) -> Result<AboutWebUi, webui::Error> {
        self.about.clone().ok_or(webui::Error::FailedCurrentVersion)
    }

    fn status(&self) -> WebUiUpdateStatus {
        self.status.borrow().clone()
    }

    fn status_stream(&self) -> BoxStream<'static, WebUiUpdateStatus> {
        Box::pin(stream::unfold(
            (self.status.subscribe(), true),
            |(mut receiver, first)| async move {
                if first {
                    let value = receiver.borrow_and_update().clone();
                    return Some((value, (receiver, false)));
                }
                receiver.changed().await.ok()?;
                let value = receiver.borrow_and_update().clone();
                Some((value, (receiver, false)))
            },
        ))
    }

    fn make_status(&self, version: &str, state: UpdateState, progress: i32) -> WebUiUpdateStatus {
        WebUiUpdateStatus {
            info: WebUiUpdateInfo {
                channel: WebUiChannel::Stable,
                tag: version.to_owned(),
            },
            state,
            progress,
        }
    }

    fn reset_status(&self) {
        self.status
            .send_replace(self.make_status("", UpdateState::Idle, 0));
    }

    async fn is_update_available(
        &self,
        _flavor: WebUiFlavor,
        raise_error: bool,
    ) -> Result<(String, bool), webui::Error> {
        match &self.update {
            Some(update) => Ok(update.clone()),
            None if raise_error => Err(webui::Error::NoCompatibleVersion),
            None => Ok((String::new(), false)),
        }
    }

    fn start_download(&self, _flavor: WebUiFlavor, version: &str) {
        self.downloads.lock().unwrap().push(version.to_owned());
        self.status
            .send_replace(self.make_status(version, UpdateState::Downloading, 0));
    }
}
