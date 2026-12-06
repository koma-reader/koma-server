use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use async_graphql::futures_util::{SinkExt, StreamExt};
use async_graphql::{ObjectType, Request, SubscriptionType};
use axum::extract::WebSocketUpgrade;
use axum::extract::ws::{CloseFrame, Message, Utf8Bytes, WebSocket};
use axum::http::HeaderMap;
use axum::http::header::SEC_WEBSOCKET_PROTOCOL;
use axum::response::Response;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::mpsc;
use tokio::task::AbortHandle;

use super::auth::UserType;
use super::context::{GraphQLContext, attach_request_data};
use super::errors::shape_errors;
use super::http::{GraphQLState, convert_user_type, resolve_http_user};
use crate::db;
use crate::user::jwt::{get_user_from_token, token_from_request};

pub const PROTOCOL_GRAPHQL_TRANSPORT_WS: &str = "graphql-transport-ws";
pub const PROTOCOL_GRAPHQL_WS: &str = "graphql-ws";
const DEFAULT_KEEP_ALIVE_INTERVAL: Duration = Duration::from_secs(30);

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

#[derive(Debug, Serialize)]
struct ServerMessage {
    #[serde(rename = "type")]
    kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    payload: Option<Value>,
}

impl ServerMessage {
    const fn simple(kind: &'static str) -> Self {
        Self {
            kind,
            id: None,
            payload: None,
        }
    }

    fn with_id(kind: &'static str, id: String, payload: Option<Value>) -> Self {
        Self {
            kind,
            id: Some(id),
            payload,
        }
    }
}

enum OutboundEvent {
    Text(String),
    Close(u16, String),
}

struct SessionContext<Q, M, S> {
    state: GraphQLState<Q, M, S>,
    protocol: WsProtocol,
    user: UserType,
    tx: mpsc::UnboundedSender<OutboundEvent>,
    operations: HashMap<String, AbortHandle>,
    keep_alive: Option<AbortHandle>,
}

impl<Q, M, S> SessionContext<Q, M, S> {
    fn send_msg(&self, msg: &ServerMessage) {
        if let Ok(json) = serde_json::to_string(msg) {
            let _ = self.tx.send(OutboundEvent::Text(json));
        }
    }

    fn cancel_operation(&mut self, id: &str) {
        if let Some(handle) = self.operations.remove(id) {
            handle.abort();
        }
    }

    fn terminate_all(&mut self) {
        for (_, handle) in self.operations.drain() {
            handle.abort();
        }
        if let Some(handle) = self.keep_alive.take() {
            handle.abort();
        }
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
) -> Response
where
    Q: ObjectType + 'static,
    M: ObjectType + 'static,
    S: SubscriptionType + 'static,
{
    let protocol = negotiate_protocol(&headers);
    upgrade
        .protocols([PROTOCOL_GRAPHQL_TRANSPORT_WS, PROTOCOL_GRAPHQL_WS])
        .on_upgrade(move |socket| run_ws_session(socket, headers, state, protocol))
}

async fn run_ws_session<Q, M, S>(
    socket: WebSocket,
    headers: HeaderMap,
    state: GraphQLState<Q, M, S>,
    protocol: WsProtocol,
) where
    Q: ObjectType + 'static,
    M: ObjectType + 'static,
    S: SubscriptionType + 'static,
{
    let initial_user = resolve_http_user(&state, &headers, None).await;
    let (mut ws_tx, mut ws_rx) = socket.split();
    let (tx, mut rx) = mpsc::unbounded_channel::<OutboundEvent>();

    let writer = tokio::spawn(async move {
        while let Some(event) = rx.recv().await {
            match event {
                OutboundEvent::Text(text) => {
                    if ws_tx
                        .send(Message::Text(Utf8Bytes::from(text)))
                        .await
                        .is_err()
                    {
                        break;
                    }
                }
                OutboundEvent::Close(code, reason) => {
                    let frame = CloseFrame {
                        code,
                        reason: Utf8Bytes::from(reason),
                    };
                    let _ = ws_tx.send(Message::Close(Some(frame))).await;
                    break;
                }
            }
        }
    });

    {
        let mut session = SessionContext {
            state,
            protocol,
            user: initial_user,
            tx,
            operations: HashMap::new(),
            keep_alive: None,
        };

        while let Some(Ok(message)) = ws_rx.next().await {
            match message {
                Message::Text(text) => {
                    if handle_text_message(&mut session, text.as_str()).await {
                        break;
                    }
                }
                Message::Close(_) => break,
                _ => {}
            }
        }

        session.terminate_all();
    }
    let _ = writer.await;
}

async fn handle_text_message<Q, M, S>(session: &mut SessionContext<Q, M, S>, text: &str) -> bool
where
    Q: ObjectType + 'static,
    M: ObjectType + 'static,
    S: SubscriptionType + 'static,
{
    let Ok(msg) = serde_json::from_str::<ClientMessage>(text) else {
        session.send_msg(&ServerMessage::simple("error"));
        return false;
    };

    match msg.kind.as_str() {
        "connection_init" => {
            handle_connection_init(session, msg.payload).await;
            false
        }
        "ping" => {
            session.send_msg(&ServerMessage::simple("pong"));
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
    payload: Option<Value>,
) {
    if session.user == UserType::Visitor
        && let Some(token) = extract_init_token(payload.as_ref())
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

    session.send_msg(&ServerMessage::simple("connection_ack"));

    if session.protocol == WsProtocol::GraphqlWs && session.keep_alive.is_none() {
        let tx = session.tx.clone();
        let handle = tokio::spawn(async move {
            let mut interval = tokio::time::interval(DEFAULT_KEEP_ALIVE_INTERVAL);
            loop {
                interval.tick().await;
                if let Ok(json) = serde_json::to_string(&ServerMessage::simple("ka"))
                    && tx.send(OutboundEvent::Text(json)).is_err()
                {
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
        session.send_msg(&ServerMessage::simple("error"));
        return false;
    };

    if session.operations.contains_key(&id) {
        let _ = session.tx.send(OutboundEvent::Close(
            4409,
            format!("Subscriber for {id} already exists"),
        ));
        return true;
    }

    let Some(payload) = msg.payload else {
        session.send_msg(&ServerMessage::with_id("error", id, None));
        return false;
    };

    let Ok(request) = serde_json::from_value::<Request>(payload) else {
        session.send_msg(&ServerMessage::with_id("error", id, None));
        return false;
    };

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

    let handle = tokio::spawn(async move {
        let mut stream = schema.execute_stream(request);
        while let Some(response) = stream.next().await {
            let server_msg = if response.errors.is_empty() {
                let payload = serde_json::to_value(&response).ok();
                ServerMessage::with_id(data_type, op_id.clone(), payload)
            } else {
                let mut payload = serde_json::to_value(&response.errors).ok();
                if let Some(json) = payload.as_mut() {
                    shape_errors(json);
                }
                ServerMessage::with_id("error", op_id.clone(), payload)
            };
            if let Ok(json) = serde_json::to_string(&server_msg)
                && tx.send(OutboundEvent::Text(json)).is_err()
            {
                return;
            }
        }
        let complete = ServerMessage::with_id("complete", op_id, None);
        if let Ok(json) = serde_json::to_string(&complete) {
            let _ = tx.send(OutboundEvent::Text(json));
        }
    });

    session.operations.insert(id, handle.abort_handle());
    false
}

fn extract_init_token(payload: Option<&Value>) -> Option<String> {
    let obj = payload?.as_object()?;
    obj.get("Authorization")
        .or_else(|| obj.get("authorization"))
        .and_then(Value::as_str)
        .map(str::to_owned)
}
