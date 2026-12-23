use std::collections::HashMap;
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;

use async_graphql::futures_util::{SinkExt, StreamExt};
use async_graphql::{ObjectType, Request, SubscriptionType};
use axum::body::Bytes;
use axum::extract::WebSocketUpgrade;
use axum::extract::ws::{CloseFrame, Message, Utf8Bytes, WebSocket};
use axum::http::HeaderMap;
use axum::http::header::SEC_WEBSOCKET_PROTOCOL;
use axum::response::Response;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::mpsc;
use tokio::task::{AbortHandle, JoinHandle};
use tokio::time::{Instant, MissedTickBehavior};

use super::auth::UserType;
use super::context::{GraphQLContext, attach_request_data};
use super::errors::HttpErrors;
use super::http::{GraphQLState, convert_user_type};
use crate::db;
use crate::user::jwt::{get_user_from_token, token_from_request};

pub const PROTOCOL_GRAPHQL_TRANSPORT_WS: &str = "graphql-transport-ws";
pub const PROTOCOL_GRAPHQL_WS: &str = "graphql-ws";
const DEFAULT_KEEP_ALIVE_INTERVAL: Duration = Duration::from_secs(30);
const IDLE_PONG_TIMEOUT: Duration = Duration::from_secs(60);
const WRITE_TIMEOUT: Duration = Duration::from_secs(15);
const OUTBOUND_CAPACITY: usize = 64;
const MAX_OPERATIONS_PER_SESSION: usize = 64;

const MSG_CONNECTION_ACK: &str = r#"{"type":"connection_ack"}"#;
const MSG_KA: &str = r#"{"type":"ka"}"#;
const MSG_PONG: &str = r#"{"type":"pong"}"#;
const MSG_ERROR: &str = r#"{"type":"error"}"#;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WsProtocol {
    GraphqlTransportWs,
    GraphqlWs,
}

impl WsProtocol {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::GraphqlTransportWs => PROTOCOL_GRAPHQL_TRANSPORT_WS,
            Self::GraphqlWs => PROTOCOL_GRAPHQL_WS,
        }
    }

    #[must_use]
    const fn data_message_type(self) -> &'static str {
        match self {
            Self::GraphqlTransportWs => "next",
            Self::GraphqlWs => "data",
        }
    }
}

#[derive(Debug, Deserialize)]
struct ClientMessage {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    payload: Option<Value>,
}

#[derive(Serialize)]
struct NextFrame<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    id: &'a str,
    payload: &'a async_graphql::Response,
}

#[derive(Serialize)]
struct ErrorFrame<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    id: &'a str,
    payload: HttpErrors<'a>,
}

#[derive(Serialize)]
struct EmptyIdFrame<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    id: &'a str,
}

enum OutboundEvent {
    Text(String),
    StaticText(&'static str),
    Ping,
    Close(u16, String),
}

type OperationMap = Arc<StdMutex<HashMap<String, (u64, AbortHandle)>>>;

struct AbortOnDrop(JoinHandle<()>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

struct OpCleanupGuard {
    operations: OperationMap,
    id: String,
    generation: u64,
}

impl Drop for OpCleanupGuard {
    fn drop(&mut self) {
        if let Ok(mut ops) = self.operations.lock()
            && ops
                .get(&self.id)
                .is_some_and(|(gen_id, _)| *gen_id == self.generation)
        {
            ops.remove(&self.id);
        }
    }
}

struct SessionContext<Q, M, S> {
    state: GraphQLState<Q, M, S>,
    protocol: WsProtocol,
    user: UserType,
    tx: mpsc::Sender<OutboundEvent>,
    operations: OperationMap,
    next_generation: u64,
    keep_alive: Option<AbortHandle>,
}

impl<Q, M, S> SessionContext<Q, M, S> {
    fn send_static(&self, text: &'static str) {
        let _ = self.tx.try_send(OutboundEvent::StaticText(text));
    }

    fn send_empty_id(&self, kind: &'static str, id: &str) {
        if let Ok(json) = serde_json::to_string(&EmptyIdFrame { kind, id }) {
            let _ = self.tx.try_send(OutboundEvent::Text(json));
        }
    }

    fn cancel_operation(&self, id: &str) {
        if let Ok(mut ops) = self.operations.lock()
            && let Some((_, handle)) = ops.remove(id)
        {
            handle.abort();
        }
    }

    fn terminate_all(&mut self) {
        if let Ok(mut ops) = self.operations.lock() {
            for (_, (_, handle)) in ops.drain() {
                handle.abort();
            }
        }
        if let Some(handle) = self.keep_alive.take() {
            handle.abort();
        }
    }
}

impl<Q, M, S> Drop for SessionContext<Q, M, S> {
    fn drop(&mut self) {
        self.terminate_all();
    }
}

#[must_use]
pub fn negotiate_protocol(headers: &HeaderMap) -> WsProtocol {
    let Some(raw) = headers
        .get(SEC_WEBSOCKET_PROTOCOL)
        .and_then(|v| v.to_str().ok())
    else {
        return WsProtocol::GraphqlTransportWs;
    };
    for part in raw.split(',') {
        let proto = part.trim();
        if proto == PROTOCOL_GRAPHQL_TRANSPORT_WS {
            return WsProtocol::GraphqlTransportWs;
        }
        if proto == PROTOCOL_GRAPHQL_WS {
            return WsProtocol::GraphqlWs;
        }
    }
    WsProtocol::GraphqlTransportWs
}

pub fn handle_ws_upgrade<Q, M, S>(
    upgrade: WebSocketUpgrade,
    headers: HeaderMap,
    state: GraphQLState<Q, M, S>,
    user: crate::user::role::UserType,
) -> Response
where
    Q: ObjectType + 'static,
    M: ObjectType + 'static,
    S: SubscriptionType + 'static,
{
    let protocol = negotiate_protocol(&headers);
    upgrade
        .protocols([PROTOCOL_GRAPHQL_TRANSPORT_WS, PROTOCOL_GRAPHQL_WS])
        .on_upgrade(move |socket| run_ws_session(socket, headers, state, protocol, user))
}

fn spawn_writer(
    mut ws_tx: async_graphql::futures_util::stream::SplitSink<WebSocket, Message>,
    mut rx: mpsc::Receiver<OutboundEvent>,
) -> AbortOnDrop {
    AbortOnDrop(tokio::spawn(async move {
        while let Some(event) = rx.recv().await {
            let is_close = matches!(event, OutboundEvent::Close(_, _));
            let message = match event {
                OutboundEvent::Text(text) => Message::Text(Utf8Bytes::from(text)),
                OutboundEvent::StaticText(text) => Message::Text(Utf8Bytes::from_static(text)),
                OutboundEvent::Ping => Message::Ping(Bytes::new()),
                OutboundEvent::Close(code, reason) => Message::Close(Some(CloseFrame {
                    code,
                    reason: Utf8Bytes::from(reason),
                })),
            };
            let sent = tokio::time::timeout(WRITE_TIMEOUT, ws_tx.send(message)).await;
            if is_close || sent.is_err() || matches!(sent, Ok(Err(_))) {
                break;
            }
        }
    }))
}

pub(crate) async fn run_ws_session<Q, M, S>(
    socket: WebSocket,
    headers: HeaderMap,
    state: GraphQLState<Q, M, S>,
    protocol: WsProtocol,
    user: crate::user::role::UserType,
) where
    Q: ObjectType + 'static,
    M: ObjectType + 'static,
    S: SubscriptionType + 'static,
{
    let initial_user = convert_user_type(user);
    let (ws_tx, mut ws_rx) = socket.split();
    let (tx, rx) = mpsc::channel::<OutboundEvent>(OUTBOUND_CAPACITY);
    let mut writer = spawn_writer(ws_tx, rx);

    {
        let mut session = SessionContext {
            state,
            protocol,
            user: initial_user,
            tx,
            operations: Arc::new(StdMutex::new(HashMap::new())),
            next_generation: 0,
            keep_alive: None,
        };
        let mut last_activity = Instant::now();
        let mut idle_check = tokio::time::interval_at(
            Instant::now() + DEFAULT_KEEP_ALIVE_INTERVAL,
            DEFAULT_KEEP_ALIVE_INTERVAL,
        );
        idle_check.set_missed_tick_behavior(MissedTickBehavior::Delay);

        let shutdown = session.state.shutdown.clone();
        loop {
            tokio::select! {
                () = shutdown.cancelled() => {
                    let _ = tokio::time::timeout(
                        Duration::from_millis(200),
                        session.tx.send(OutboundEvent::Close(
                            1001,
                            "Server shutting down".to_owned(),
                        )),
                    )
                    .await;
                    break;
                }
                _ = &mut writer.0 => break,
                _ = idle_check.tick() => {
                    if last_activity.elapsed() >= IDLE_PONG_TIMEOUT {
                        break;
                    }
                }
                incoming = ws_rx.next() => {
                    let Some(Ok(message)) = incoming else {
                        break;
                    };
                    last_activity = Instant::now();
                    match message {
                        Message::Text(text) => {
                            if handle_text_message(&mut session, text.as_str()).await {
                                break;
                            }
                        }
                        Message::Close(_) => break,
                        Message::Ping(_) | Message::Pong(_) | Message::Binary(_) => {}
                    }
                }
            }
        }
    }
    let _ = tokio::time::timeout(Duration::from_secs(2), &mut writer.0).await;
}

async fn handle_text_message<Q, M, S>(session: &mut SessionContext<Q, M, S>, text: &str) -> bool
where
    Q: ObjectType + 'static,
    M: ObjectType + 'static,
    S: SubscriptionType + 'static,
{
    let Ok(msg) = serde_json::from_str::<ClientMessage>(text) else {
        session.send_static(MSG_ERROR);
        return false;
    };

    match msg.kind.as_str() {
        "connection_init" => {
            handle_connection_init(session, msg.payload.as_ref()).await;
            false
        }
        "ping" => {
            session.send_static(MSG_PONG);
            false
        }
        "pong" => false,
        "subscribe" | "start" => handle_subscribe(session, msg),
        "connection_terminate" => true,
        _ => {
            if let Some(id) = msg.id.as_deref() {
                session.cancel_operation(id);
            }
            false
        }
    }
}

async fn handle_connection_init<Q, M, S>(
    session: &mut SessionContext<Q, M, S>,
    payload: Option<&Value>,
) {
    if session.user == UserType::Visitor
        && let Some(token) = extract_init_token(payload)
        && let Ok(conn) = db::connect(&session.state.db).await
    {
        let normalized = token_from_request(Some(&token), None, None);
        let resolved = get_user_from_token(
            &conn,
            &session.state.config,
            &session.state.jwt_secret,
            normalized.as_deref(),
        )
        .await;
        session.user = convert_user_type(resolved);
    }

    session.send_static(MSG_CONNECTION_ACK);

    if session.keep_alive.is_none() {
        let tx = session.tx.clone();
        let protocol = session.protocol;
        let handle = tokio::spawn(async move {
            let mut interval = match protocol {
                WsProtocol::GraphqlWs => tokio::time::interval(DEFAULT_KEEP_ALIVE_INTERVAL),
                WsProtocol::GraphqlTransportWs => tokio::time::interval_at(
                    Instant::now() + DEFAULT_KEEP_ALIVE_INTERVAL,
                    DEFAULT_KEEP_ALIVE_INTERVAL,
                ),
            };
            interval.set_missed_tick_behavior(MissedTickBehavior::Delay);
            loop {
                interval.tick().await;
                let event = match protocol {
                    WsProtocol::GraphqlWs => OutboundEvent::StaticText(MSG_KA),
                    WsProtocol::GraphqlTransportWs => OutboundEvent::Ping,
                };
                if tx.send(event).await.is_err() {
                    break;
                }
            }
        });
        session.keep_alive = Some(handle.abort_handle());
    }
}

fn handle_subscribe<Q, M, S>(session: &mut SessionContext<Q, M, S>, msg: ClientMessage) -> bool
where
    Q: ObjectType + 'static,
    M: ObjectType + 'static,
    S: SubscriptionType + 'static,
{
    let Some(id) = msg.id else {
        session.send_static(MSG_ERROR);
        return false;
    };

    let Some(payload) = msg.payload else {
        session.send_empty_id("error", &id);
        return false;
    };

    let Ok(request) = serde_json::from_value::<Request>(payload) else {
        session.send_empty_id("error", &id);
        return false;
    };

    let Ok(mut ops) = session.operations.lock() else {
        return false;
    };
    if ops.contains_key(&id) {
        drop(ops);
        let _ = session.tx.try_send(OutboundEvent::Close(
            4409,
            format!("Subscriber for {id} already exists"),
        ));
        return true;
    }
    if ops.len() >= MAX_OPERATIONS_PER_SESSION {
        drop(ops);
        session.send_empty_id("error", &id);
        return false;
    }

    let request = attach_request_data(
        request,
        GraphQLContext::new(Arc::clone(&session.state.db), session.user.clone())
            .with_sources(session.state.sources.clone())
            .with_trackers(session.state.trackers.clone()),
    );
    let schema = session.state.schema.clone();
    let tx = session.tx.clone();
    let data_type = session.protocol.data_message_type();
    let op_id = id.clone();
    let operations = Arc::clone(&session.operations);
    session.next_generation = session.next_generation.wrapping_add(1);
    let generation = session.next_generation;

    let handle = tokio::spawn(async move {
        let _cleanup = OpCleanupGuard {
            operations,
            id: op_id.clone(),
            generation,
        };
        let mut stream = schema.execute_stream(request);
        while let Some(response) = stream.next().await {
            let encoded = if response.errors.is_empty() {
                serde_json::to_string(&NextFrame {
                    kind: data_type,
                    id: &op_id,
                    payload: &response,
                })
            } else {
                serde_json::to_string(&ErrorFrame {
                    kind: "error",
                    id: &op_id,
                    payload: HttpErrors(&response.errors),
                })
            };
            if let Ok(json) = encoded
                && tx.send(OutboundEvent::Text(json)).await.is_err()
            {
                return;
            }
        }
        if let Ok(json) = serde_json::to_string(&EmptyIdFrame {
            kind: "complete",
            id: &op_id,
        }) {
            let _ = tx.send(OutboundEvent::Text(json)).await;
        }
    });

    ops.insert(id, (generation, handle.abort_handle()));
    false
}

fn extract_init_token(payload: Option<&Value>) -> Option<String> {
    let obj = payload?.as_object()?;
    obj.get("Authorization")
        .or_else(|| obj.get("authorization"))
        .and_then(Value::as_str)
        .map(str::to_owned)
}
