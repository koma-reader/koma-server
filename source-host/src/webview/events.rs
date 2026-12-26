use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use base64::{Engine, engine::general_purpose::STANDARD};
use regex::Regex;
use serde_json::{Value, json};
use suwayomi_source_api::{CapturedRequest, InterceptAction, InterceptRule, WaitUntil};
use tokio::sync::{mpsc, watch};
use tokio::time::{Instant, sleep_until, timeout};

use super::{Result, WebViewError, guard, session::Tab, string};

const BODY_BYTES: usize = 4 * 1024 * 1024;
pub(super) const SESSION_BYTES: usize = 16 * 1024 * 1024;

pub(super) fn terminal(event: &Value, allow_private: bool) -> bool {
    match event["method"].as_str() {
        Some("Inspector.targetCrashed" | "Inspector.detached") => true,
        Some("Network.responseReceived") if !allow_private => {
            guard::blocked_peer(&event["params"]["response"])
        }
        Some("Network.requestWillBeSent") if !allow_private => {
            guard::blocked_peer(&event["params"]["redirectResponse"])
        }
        _ => false,
    }
}

pub(super) struct Rule {
    substring: Option<String>,
    regex: Option<Regex>,
    action: InterceptAction,
}

impl Rule {
    pub fn new(rule: InterceptRule) -> Result<Self> {
        Ok(Self {
            substring: rule.url_substring,
            regex: rule.url_regex.as_deref().map(Regex::new).transpose()?,
            action: rule.action,
        })
    }

    pub fn matches(&self, url: &str) -> bool {
        self.substring.as_ref().is_none_or(|s| url.contains(s))
            && self.regex.as_ref().is_none_or(|r| r.is_match(url))
    }
}

#[derive(Default)]
pub(super) struct Progress {
    dom: Option<String>,
    load: Option<String>,
    inflight: HashSet<String>,
    quiet: Option<Instant>,
}

impl Progress {
    fn update(&mut self, method: &str, p: &Value) {
        match method {
            "Page.lifecycleEvent" => match p["name"].as_str() {
                Some("DOMContentLoaded") => self.dom = p["loaderId"].as_str().map(str::to_owned),
                Some("load") => self.load = p["loaderId"].as_str().map(str::to_owned),
                _ => {}
            },
            "Network.requestWillBeSent" => {
                if let Some(id) = p["requestId"].as_str() {
                    self.inflight.insert(id.to_owned());
                }
                self.quiet = None;
            }
            "Network.loadingFinished" | "Network.loadingFailed" => {
                if let Some(id) = p["requestId"].as_str() {
                    self.inflight.remove(id);
                }
                if self.inflight.is_empty() {
                    self.quiet = Some(Instant::now());
                }
            }
            _ => {}
        }
    }

    pub async fn wait(
        mut rx: watch::Receiver<Self>,
        loader: Option<&str>,
        until: WaitUntil,
    ) -> Result<()> {
        loop {
            let deadline = {
                let progress = rx.borrow_and_update();
                let ready = if until == WaitUntil::Load {
                    &progress.load
                } else {
                    &progress.dom
                };
                if loader.is_none() || ready.as_deref() == loader {
                    if until != WaitUntil::NetworkIdle {
                        return Ok(());
                    }
                    progress
                        .quiet
                        .map(|start| start + Duration::from_millis(500))
                } else {
                    None
                }
            };
            if let Some(deadline) = deadline {
                tokio::select! {
                    () = sleep_until(deadline) => return Ok(()),
                    _ = rx.changed() => {}
                }
            } else {
                rx.changed().await.map_err(|_| WebViewError::Disconnected)?;
            }
        }
    }
}

fn headers(value: &Value) -> Vec<(String, String)> {
    value
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned())))
        .collect()
}

fn header_bytes(headers: &[(String, String)]) -> usize {
    headers
        .iter()
        .map(|(name, value)| name.len() + value.len())
        .sum()
}

fn capture(p: &Value) -> Result<CapturedRequest> {
    let req = &p["request"];
    Ok(CapturedRequest {
        url: string(req, "url")?,
        method: string(req, "method")?,
        headers: headers(&req["headers"]),
        post_data: req["postData"].as_str().map(str::to_owned),
        status: None,
        response_headers: Vec::new(),
        response_body: None,
    })
}

fn decode_body(value: &Value, remaining: usize) -> Option<Vec<u8>> {
    let body = value["body"].as_str()?;
    let limit = remaining.min(BODY_BYTES);
    if value["base64Encoded"] == true {
        if body.len() > limit.div_ceil(3) * 4 {
            return None;
        }
        STANDARD
            .decode(body)
            .ok()
            .filter(|bytes| bytes.len() <= limit)
    } else {
        (body.len() <= limit).then(|| body.as_bytes().to_vec())
    }
}

fn remember(history: &watch::Sender<VecDeque<CapturedRequest>>, item: CapturedRequest) {
    history.send_modify(|items| {
        if items.len() >= 256 {
            items.pop_front();
        }
        items.push_back(item);
    });
}

impl Tab {
    async fn reserve(&self, bytes: usize) -> bool {
        let mut budget = self.capture_budget.lock().await;
        if bytes > *budget {
            return false;
        }
        *budget -= bytes;
        true
    }

    async fn capture_request(&self, params: &Value) -> Option<CapturedRequest> {
        let item = capture(params).ok()?;
        let bytes = item.url.len()
            + item.method.len()
            + header_bytes(&item.headers)
            + item.post_data.as_ref().map_or(0, String::len);
        self.reserve(bytes).await.then_some(item)
    }

    pub async fn enable_fetch(&self, id: &str) -> Result<()> {
        for (method, params) in [
            (
                "Network.enable",
                json!({"maxResourceBufferSize":BODY_BYTES,"maxTotalBufferSize":SESSION_BYTES,"maxPostDataSize":65536}),
            ),
            ("Network.setBypassServiceWorker", json!({"bypass":true})),
            (
                "Network.setBlockedURLs",
                json!({"urls":["ws://*","wss://*","file://*","ftp://*"]}),
            ),
            ("Fetch.enable", json!({})),
            (
                "Target.setAutoAttach",
                json!({"autoAttach":true,"waitForDebuggerOnStart":true,"flatten":true}),
            ),
        ] {
            match self.cdp.call(Some(id), method, params).await {
                Err(WebViewError::Protocol(error))
                    if id != self.id && method == "Fetch.enable" && error.contains("-32601") =>
                {
                    self.cdp
                        .call(Some(id), "Network.setBlockedURLs", json!({"urls":["*"]}))
                        .await?;
                }
                result => {
                    result?;
                }
            }
        }
        Ok(())
    }

    fn attach_child(self: &Arc<Self>, params: &Value) {
        let Ok(id) = string(params, "sessionId") else {
            self.closed.cancel();
            return;
        };
        let tab = Arc::clone(self);
        let info = &params["targetInfo"];
        if info["type"] == "page" {
            let target = info["targetId"].clone();
            tokio::spawn(async move {
                let _ = tab
                    .cdp
                    .call(None, "Target.closeTarget", json!({"targetId":target}))
                    .await;
            });
            return;
        }
        tokio::spawn(async move {
            let result = async {
                let events = tab
                    .cdp
                    .subscribe(id.clone(), None, tab.closed.clone(), tab.allow_private)
                    .await?;
                tab.enable_fetch(&id).await?;
                tab.cdp
                    .call(Some(&id), "Runtime.runIfWaitingForDebugger", json!({}))
                    .await?;
                Arc::clone(&tab).events(events, false).await;
                Ok::<_, WebViewError>(())
            };
            tokio::select! {
                () = tab.closed.cancelled() => {},
                res = result => if let Err(error) = res {
                    tab.status(error.to_string()).await;
                    tab.closed.cancel();
                }
            }
        });
    }

    async fn action(&self, url: &str) -> Option<InterceptAction> {
        self.rules
            .read()
            .await
            .iter()
            .filter(|rule| rule.matches(url))
            .map(|rule| rule.action)
            .max_by_key(|a| match a {
                InterceptAction::Block => 3,
                InterceptAction::CaptureBody => 2,
                InterceptAction::Capture => 1,
            })
    }

    async fn paused(&self, session: &str, p: &Value) -> Result<()> {
        let id = string(p, "requestId")?;
        let url = string(&p["request"], "url")?;
        let action = self.action(&url).await;
        if action == Some(InterceptAction::Block)
            || (self.options.block_images && p["resourceType"] == "Image")
            || !matches!(
                timeout(self.duration, guard::check(&url, self.allow_private)).await,
                Ok(Ok(_))
            )
        {
            self.cdp
                .call(
                    Some(session),
                    "Fetch.failRequest",
                    json!({"requestId":id,"errorReason":"BlockedByClient"}),
                )
                .await?;
        } else if let Some(body) = self.document(p, &url).await {
            self.cdp.call(Some(session),"Fetch.fulfillRequest",json!({"requestId":id,"responseCode":200,"responseHeaders":[{"name":"Content-Type","value":"text/html; charset=utf-8"}],"body":body})).await?;
        } else {
            if action.is_none()
                && let Some(item) = self.capture_request(p).await
            {
                remember(&self.observed, item);
            }
            self.cdp
                .call(
                    Some(session),
                    "Fetch.continueRequest",
                    json!({"requestId":id}),
                )
                .await?;
        }
        Ok(())
    }

    async fn document(&self, p: &Value, url: &str) -> Option<String> {
        if p["resourceType"] != "Document" || p["frameId"] != self.target {
            return None;
        }
        let mut document = self.document.lock().await;
        if document.as_ref().is_some_and(|(base, _)| base == url) {
            document.take().map(|(_, html)| STANDARD.encode(html))
        } else {
            None
        }
    }

    async fn track(&self, event: &Value, pending: &mut HashMap<String, (CapturedRequest, bool)>) {
        let params = &event["params"];
        let Some(id) = params["requestId"].as_str() else {
            return;
        };
        match event["method"].as_str() {
            Some("Network.requestWillBeSent") => {
                pending.remove(id);
                if pending.len() < 256
                    && let Some(url) = params["request"]["url"].as_str()
                    && let Some(action @ (InterceptAction::Capture | InterceptAction::CaptureBody)) =
                        self.action(url).await
                    && let Some(item) = self.capture_request(params).await
                {
                    pending.insert(
                        id.to_owned(),
                        (item, action == InterceptAction::CaptureBody),
                    );
                }
            }
            Some("Network.responseReceived") => {
                if let Some((item, _)) = pending.get_mut(id) {
                    let response = &params["response"];
                    item.status = response["status"]
                        .as_u64()
                        .and_then(|n| u16::try_from(n).ok());
                    let response_headers = headers(&response["headers"]);
                    if self.reserve(header_bytes(&response_headers)).await {
                        item.response_headers = response_headers;
                    }
                }
            }
            Some("Network.loadingFinished") => {
                if let Some((mut item, body)) = pending.remove(id) {
                    if body && let Some(session) = event["sessionId"].as_str() {
                        let mut budget = self.capture_budget.lock().await;
                        if *budget > 0
                            && let Ok(value) = self
                                .cdp
                                .call(
                                    Some(session),
                                    "Network.getResponseBody",
                                    json!({"requestId":id}),
                                )
                                .await
                        {
                            item.response_body = decode_body(&value, *budget);
                            *budget -= item.response_body.as_ref().map_or(0, Vec::len);
                        }
                    }
                    remember(&self.captured, item);
                }
            }
            Some("Network.loadingFailed") => {
                pending.remove(id);
            }
            _ => {}
        }
    }

    pub async fn events(self: Arc<Self>, mut events: mpsc::Receiver<Value>, main: bool) {
        let mut pending = HashMap::new();
        while let Some(event) = events.recv().await {
            let Some(method) = event["method"].as_str() else {
                continue;
            };
            let params = &event["params"];
            match method {
                "Target.attachedToTarget" => self.attach_child(params),
                "Fetch.requestPaused" => {
                    let tab = Arc::clone(&self);
                    tokio::spawn(async move {
                        let Some(session) = event["sessionId"].as_str() else {
                            return;
                        };
                        let result = tokio::select! {
                            biased;
                            () = tab.closed.cancelled() => return,
                            result = tab.paused(session, &event["params"]) => result,
                        };
                        if let Err(e) = result {
                            let _ = tab.cdp.call(Some(session),"Fetch.failRequest",json!({"requestId":event["params"]["requestId"],"errorReason":"Failed"})).await;
                            tab.status(e.to_string()).await;
                        }
                    });
                }
                "Network.requestWillBeSent"
                | "Network.responseReceived"
                | "Network.loadingFinished"
                | "Network.loadingFailed"
                | "Page.lifecycleEvent" => {
                    self.track(&event, &mut pending).await;
                    if method != "Page.lifecycleEvent" || params["frameId"] == self.target {
                        self.progress
                            .send_modify(|state| state.update(method, params));
                    }
                }
                _ if main && self.interactive.is_some() => {
                    self.interactive_event(method, params).await;
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_rebound_peers_and_crash_events() {
        for peer in [
            "127.0.0.1",
            "10.0.0.1",
            "[::1]",
            "fe80::1",
            "169.254.169.254",
        ] {
            let event = json!({"method":"Network.responseReceived","params":{"response":{"remoteIPAddress":peer}}});
            assert!(terminal(&event, false));
            assert!(!terminal(&event, true));
        }
        assert!(!terminal(
            &json!({"method":"Network.responseReceived","params":{"response":{"remoteIPAddress":"8.8.8.8"}}}),
            false
        ));
        assert!(terminal(&json!({"method":"Inspector.targetCrashed"}), true));
    }

    #[test]
    fn capture_checks_both_limits_before_storing_bodies() {
        let encoded = json!({"body":"YWJj","base64Encoded":true});
        assert_eq!(decode_body(&encoded, 3).unwrap(), b"abc");
        assert!(decode_body(&encoded, 2).is_none());
        let body = json!({"body":"a".repeat(BODY_BYTES+1)});
        assert!(decode_body(&body, SESSION_BYTES).is_none());
        assert!(decode_body(&json!({"body":"abc"}), 2).is_none());
    }
}
