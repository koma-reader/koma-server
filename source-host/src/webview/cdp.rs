use std::collections::HashMap;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot};
use tokio_tungstenite::{connect_async, tungstenite::Message};
use tokio_util::sync::CancellationToken;
use url::Url;

use super::{Result, WebViewError, string};

type Reply = oneshot::Sender<Result<Value>>;

enum Command {
    Send(Value, Reply),
    Subscribe(String, Subscription),
}

struct Subscription {
    events: mpsc::Sender<Value>,
    target: Option<String>,
    closed: CancellationToken,
    allow_private: bool,
}

impl Drop for Subscription {
    fn drop(&mut self) {
        if self.target.is_some() {
            self.closed.cancel();
        }
    }
}

#[derive(Clone)]
pub(super) struct Cdp {
    tx: mpsc::Sender<Command>,
    timeout: Duration,
}

async fn websocket_url(endpoint: &str) -> Result<String> {
    let mut url = Url::parse(endpoint)?;
    match url.scheme() {
        "ws" | "wss" => Ok(endpoint.to_owned()),
        "http" | "https" => {
            url.set_path("/json/version");
            let version = reqwest::get(url)
                .await?
                .error_for_status()?
                .json::<Value>()
                .await?;
            string(&version, "webSocketDebuggerUrl")
        }
        _ => Err(WebViewError::Protocol(
            "Invalid CDP endpoint scheme".to_owned(),
        )),
    }
}

impl Cdp {
    pub async fn connect(endpoint: &str, timeout: Duration) -> Result<Self> {
        let url = websocket_url(endpoint).await?;
        let (mut socket, _) = connect_async(url)
            .await
            .map_err(|e| WebViewError::Protocol(e.to_string()))?;
        let (tx, mut rx) = mpsc::channel(128);
        tokio::spawn(async move {
            let mut pending = HashMap::new();
            let mut sessions = HashMap::new();
            let mut id = 0_u64;
            loop {
                tokio::select! {
                    cmd = rx.recv() => match cmd {
                        None => break,
                        Some(Command::Subscribe(session,events)) => { sessions.insert(session,events); }
                        Some(Command::Send(mut payload,reply)) => {
                            id += 1;
                            payload["id"] = json!(id);
                            pending.retain(|_,sender: &mut Reply| !sender.is_closed());
                            pending.insert(id,reply);
                            let message = Message::Text(payload.to_string().into());
                            if !matches!(tokio::time::timeout(timeout,socket.send(message)).await, Ok(Ok(()))) { break }
                        }
                    },
                    message = socket.next() => match message {
                        Some(Ok(Message::Text(text))) => {
                            let Ok(value) = serde_json::from_str::<Value>(&text) else { break };
                            route(value,&mut pending,&mut sessions);
                        }
                        Some(Ok(Message::Close(_)) | Err(_)) | None => break,
                        _ => {}
                    },
                }
            }
        });
        Ok(Self { tx, timeout })
    }

    pub async fn closed(&self) {
        self.tx.closed().await;
    }

    pub fn disconnected(&self) -> bool {
        self.tx.is_closed()
    }

    pub async fn subscribe(
        &self,
        session: String,
        target: Option<String>,
        closed: CancellationToken,
        allow_private: bool,
    ) -> Result<mpsc::Receiver<Value>> {
        let (tx, rx) = mpsc::channel(1024);
        self.tx
            .send(Command::Subscribe(
                session,
                Subscription {
                    events: tx,
                    target,
                    closed,
                    allow_private,
                },
            ))
            .await
            .map_err(|_| WebViewError::Disconnected)?;
        Ok(rx)
    }

    pub async fn call(
        &self,
        session: Option<&str>,
        method: &'static str,
        params: Value,
    ) -> Result<Value> {
        let mut cmd = json!({"method":method,"params":params});
        if let Some(session) = session {
            cmd["sessionId"] = json!(session);
        }
        let (tx, rx) = oneshot::channel();
        tokio::time::timeout(self.timeout, async {
            self.tx
                .send(Command::Send(cmd, tx))
                .await
                .map_err(|_| WebViewError::Disconnected)?;
            rx.await.map_err(|_| WebViewError::Disconnected)?
        })
        .await
        .map_err(|_| WebViewError::Timeout(method))?
    }
}

fn route(
    mut event: Value,
    pending: &mut HashMap<u64, Reply>,
    sessions: &mut HashMap<String, Subscription>,
) {
    if let Some(id) = event["id"].as_u64() {
        if let Some(reply) = pending.remove(&id) {
            let result = if let Some(error) = event.get("error") {
                Err(WebViewError::Protocol(error.to_string()))
            } else {
                Ok(event["result"].take())
            };
            let _ = reply.send(result);
        }
    } else if event["method"] == "Target.detachedFromTarget" {
        if let Some(id) = event["params"]["sessionId"].as_str() {
            sessions.remove(id);
        }
    } else {
        if matches!(
            event["method"].as_str(),
            Some("Target.targetDestroyed" | "Target.targetCrashed")
        ) && let Some(target) = event["params"]["targetId"].as_str()
        {
            sessions.retain(|_, sub| sub.target.as_deref() != Some(target));
        }
        let id = event["sessionId"].as_str().unwrap_or_default().to_owned();
        let Some(sub) = sessions.get(&id) else { return };
        if super::events::terminal(&event, sub.allow_private) || sub.events.try_send(event).is_err()
        {
            sub.closed.cancel();
            sessions.remove(&id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_events_cancel_before_any_later_reply() {
        for event in [
            json!({"method":"Network.responseReceived","sessionId":"main","params":{"response":{"remoteIPAddress":"127.0.0.1"}}}),
            json!({"method":"Inspector.targetCrashed","sessionId":"main"}),
            json!({"method":"Target.targetDestroyed","params":{"targetId":"tab"}}),
            json!({"method":"Target.detachedFromTarget","params":{"sessionId":"main"}}),
        ] {
            let closed = CancellationToken::new();
            let (events, mut rx) = mpsc::channel(1);
            let mut sessions = HashMap::from([(
                "main".to_owned(),
                Subscription {
                    events,
                    target: Some("tab".to_owned()),
                    closed: closed.clone(),
                    allow_private: false,
                },
            )]);
            route(event, &mut HashMap::new(), &mut sessions);
            assert!(closed.is_cancelled());
            assert!(rx.try_recv().is_err());
        }
    }
}
