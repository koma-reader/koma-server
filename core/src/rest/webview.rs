use std::collections::{HashMap, VecDeque};
use std::sync::Arc;

use async_graphql::futures_util::FutureExt;
use axum::extract::ws::{CloseFrame, Message, WebSocket, rejection::WebSocketUpgradeRejection};
use axum::extract::{Extension, Query, State, WebSocketUpgrade};
use axum::http::header::{CONTENT_TYPE, HOST, ORIGIN};
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use serde::Deserialize;
use serde_json::{Value, json};
use suwayomi_source_host::webview::{
    InteractiveEvent, InteractiveEvents, InteractiveSession, WebViewError,
};

use crate::server::ResolvedUser;
use crate::user::jwt::{AuthMode, auth_mode};
use crate::user::role::UserType;

use super::{RestDeps, RestError, header_value, resolved_user};

const TEMPLATE: &str = include_str!("../../assets/webview.html");

const FORM_UNRESERVED: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'.')
    .remove(b'-')
    .remove(b'*')
    .remove(b'_');

fn valid_origin(headers: &HeaderMap) -> bool {
    let mut origins = headers.get_all(ORIGIN).iter();
    let Some(value) = origins.next() else {
        return true;
    };
    let Some(origin) = value.to_str().ok().and_then(|s| url::Url::parse(s).ok()) else {
        return false;
    };
    if origins.next().is_some()
        || !matches!(origin.scheme(), "http" | "https")
        || !origin.username().is_empty()
        || origin.password().is_some()
        || origin.path() != "/"
        || origin.query().is_some()
        || origin.fragment().is_some()
    {
        return false;
    }
    [headers.get(HOST), headers.get("x-forwarded-host")]
        .into_iter()
        .flatten()
        .filter_map(|h| h.to_str().ok()?.parse::<axum::http::uri::Authority>().ok())
        .any(|host| {
            !host.as_str().contains('@')
                && origin
                    .host_str()
                    .is_some_and(|s| host.host().eq_ignore_ascii_case(s))
                && host.port_u16().map_or_else(
                    || origin.port().is_none(),
                    |port| Some(port) == origin.port_or_known_default(),
                )
        })
}

pub async fn webview(
    State(deps): State<Arc<RestDeps>>,
    resolved: Option<Extension<ResolvedUser>>,
    headers: HeaderMap,
    uri: Uri,
    Query(query): Query<HashMap<String, String>>,
    ws: Result<WebSocketUpgrade, WebSocketUpgradeRejection>,
) -> Result<Response, RestError> {
    let mode = auth_mode(&deps.config);
    if let Ok(upgrade) = ws {
        if !valid_origin(&headers) {
            return Ok(StatusCode::FORBIDDEN.into_response());
        }
        let authorized = match mode {
            AuthMode::None => true,
            AuthMode::BasicAuth => super::basic_credentials_valid(&deps, &headers),
            AuthMode::SimpleLogin | AuthMode::UiLogin => {
                let user = resolved_user(&deps, resolved, &headers, &query).await?;
                !matches!(user, UserType::Visitor)
            }
        };
        return Ok(upgrade.on_upgrade(move |mut socket| async move {
            if authorized {
                let _ = interact(&mut socket, &deps).await;
            } else {
                let _ = send(
                    &mut socket,
                    Message::Close(Some(CloseFrame {
                        code: 1011,
                        reason: "Unauthorized".into(),
                    })),
                )
                .await;
            }
        }));
    }
    if mode == AuthMode::SimpleLogin {
        let user = resolved_user(&deps, resolved, &headers, &query).await?;
        if matches!(user, UserType::Visitor) {
            return Err(RestError::Redirect(login_redirect(&uri)));
        }
    }
    let locale = deps
        .localization
        .ctx_to_locale(
            query.get("lang").map(String::as_str),
            header_value(&headers, axum::http::header::ACCEPT_LANGUAGE),
        )
        .map_err(|error| RestError::Internal(error.to_string()))?;
    let body = render(TEMPLATE, |key| {
        deps.localization
            .localized(key, &locale)
            .map_err(|error| RestError::Internal(error.to_string()))
    })?;
    Ok((StatusCode::OK, [(CONTENT_TYPE, "text/html")], body).into_response())
}

fn login_redirect(uri: &Uri) -> String {
    let target = match uri.query() {
        Some(query) => format!("{}?{query}", uri.path()),
        None => uri.path().to_owned(),
    };
    format!(
        "/login.html?redirect={}",
        utf8_percent_encode(&target, FORM_UNRESERVED)
            .to_string()
            .replace("%20", "+")
    )
}

pub(crate) fn render(
    template: &str,
    lookup: impl Fn(&str) -> Result<String, RestError>,
) -> Result<String, RestError> {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let end = after
            .find("}}")
            .ok_or_else(|| RestError::Internal("unterminated template key".to_owned()))?;
        out.push_str(&escape_html(&lookup(&after[..end])?));
        rest = &after[end + 2..];
    }
    out.push_str(rest);
    Ok(out)
}

fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
enum Command {
    Ping,
    LoadUrl {
        url: String,
        #[serde(flatten)]
        size: Size,
    },
    Resize(Size),
    FrameReceived,
    Event(Input),
    Copy,
    Paste {
        data: String,
    },
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Size {
    width: u32,
    height: u32,
}

impl Size {
    fn dimensions(self) -> (u32, u32) {
        let dimension = |value: u32, fallback| {
            if value == 0 {
                fallback
            } else {
                value.min(8192)
            }
        };
        (dimension(self.width, 1280), dimension(self.height, 720))
    }
}

#[derive(Deserialize, Default)]
#[serde(default, rename_all = "camelCase")]
#[expect(
    clippy::struct_excessive_bools,
    reason = "DOM modifier keys are independent"
)]
struct Input {
    event_type: String,
    click_x: f64,
    click_y: f64,
    button: i32,
    ctrl_key: bool,
    shift_key: bool,
    alt_key: bool,
    meta_key: bool,
    key: String,
    delta_y: f64,
}

impl Input {
    async fn dispatch(self, session: &InteractiveSession) -> Result<(), WebViewError> {
        let modifiers = u8::from(self.alt_key)
            | u8::from(self.ctrl_key) << 1
            | u8::from(self.meta_key) << 2
            | u8::from(self.shift_key) << 3;
        let (x, y) = (self.click_x, self.click_y);
        match self.event_type.as_str() {
            kind @ ("mousedown" | "mouseup" | "mousemove") => {
                session
                    .dispatch_mouse(kind, x, y, self.button, modifiers)
                    .await
            }
            "wheel" => {
                session
                    .dispatch_wheel(x, y, 0.0, self.delta_y, modifiers)
                    .await
            }
            kind @ ("keydown" | "keyup") => session.dispatch_key(kind, &self.key, modifiers).await,
            _ => Ok(()),
        }
    }
}

fn message(value: &Value) -> Message {
    Message::Text(value.to_string().into())
}

async fn command(socket: &mut WebSocket) -> Option<Command> {
    while let Some(Ok(frame)) = socket.recv().await {
        match frame {
            Message::Close(_) => break,
            Message::Text(text) => {
                if let Ok(command) = serde_json::from_str(&text) {
                    return Some(command);
                }
            }
            _ => {}
        }
    }
    None
}

async fn send(socket: &mut WebSocket, frame: Message) -> Result<(), axum::Error> {
    tokio::time::timeout(std::time::Duration::from_secs(10), socket.send(frame))
        .await
        .map_err(axum::Error::new)?
}

async fn interact(socket: &mut WebSocket, deps: &RestDeps) -> Result<(), axum::Error> {
    loop {
        let input = tokio::select! {
            () = deps.tasks.token().cancelled() => return Ok(()),
            input = command(socket) => input,
        };
        match input {
            None => return Ok(()),
            Some(Command::Ping) => send(socket, message(&json!({"type":"pong"}))).await?,
            Some(Command::LoadUrl { url, size }) => {
                let (width, height) = size.dimensions();
                match deps.browser.open_interactive(width, height).await {
                    Ok((session, events)) => {
                        let result = tokio::select! {
                            () = deps.tasks.token().cancelled() => Ok(()),
                            () = session.closed() => send(socket, Message::Close(None)).await,
                            result = drive(socket, &session, events, url) => result,
                        };
                        let _ = session.close().await;
                        return result;
                    }
                    Err(error) => send(socket, load_error(&url, &error)).await?,
                }
            }
            _ => {}
        }
    }
}

fn load_error(url: &str, error: &WebViewError) -> Message {
    message(&json!({"type":"load","url":url,"title":"","error":error.to_string()}))
}

async fn drive(
    socket: &mut WebSocket,
    session: &InteractiveSession,
    mut events: InteractiveEvents,
    url: String,
) -> Result<(), axum::Error> {
    let mut pending = VecDeque::new();
    let load = |url: String| async move { session.load_url(&url).await }.fuse();
    let mut navigation = Box::pin(load(url));
    loop {
        let input = tokio::select! {
            _ = &mut navigation => continue,
            event = events.recv() => {
                let Some(event) = event else { return send(socket, Message::Close(None)).await };
                send(socket, forward(event, session, &mut pending).await).await?;
                continue;
            }
            input = command(socket) => input,
        };
        let Some(input) = input else { break };
        let result = match input {
            Command::Ping => {
                send(socket, message(&json!({"type":"pong"}))).await?;
                continue;
            }
            Command::LoadUrl { url, .. } => {
                navigation = Box::pin(load(url));
                continue;
            }
            Command::Resize(size) => {
                let (width, height) = size.dimensions();
                session.resize(width, height).await
            }
            Command::FrameReceived => {
                let Some(id) = pending.pop_front() else {
                    continue;
                };
                session.ack_frame(id).await
            }
            Command::Event(input) => input.dispatch(session).await,
            Command::Copy => session.copy().await,
            Command::Paste { data } => session.paste(&data).await,
        };
        if let Err(error) = result {
            send(
                socket,
                message(&json!({"type":"statusChange","message":error.to_string()})),
            )
            .await?;
        }
    }
    Ok(())
}

async fn forward(
    event: InteractiveEvent,
    session: &InteractiveSession,
    pending: &mut VecDeque<i64>,
) -> Message {
    message(&match event {
        InteractiveEvent::Frame {
            jpeg,
            cdp_session_id,
        } => {
            if pending.len() >= 8
                && let Some(id) = pending.pop_front()
            {
                let _ = session.ack_frame(id).await;
            }
            pending.push_back(cdp_session_id);
            return Message::Binary(jpeg.into());
        }
        InteractiveEvent::AddressChange { url, title } => {
            json!({"type":"addressChange", "url":url, "title":title})
        }
        InteractiveEvent::StatusChange { message } => {
            json!({"type":"statusChange", "message":message})
        }
        InteractiveEvent::Load { url, title, error } => {
            json!({"type":"load", "url":url, "title":title, "error":error})
        }
        InteractiveEvent::Console {
            severity,
            source,
            line,
            message,
        } => {
            json!({"type":"consoleMessage","severity":severity,"source":source,"line":line,"message":message})
        }
        InteractiveEvent::Copy { content } => json!({"type":"copy", "content":content}),
    })
}
