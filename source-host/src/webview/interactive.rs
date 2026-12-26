use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use std::sync::{Arc, Mutex};
use suwayomi_source_api::{OpenOptions, WaitUntil};
use tokio::sync::{Notify, mpsc};
use tokio_util::sync::CancellationToken;

use super::{
    CdpWebView, Result, WebViewError,
    session::{Session, Tab},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InteractiveEvent {
    Frame {
        jpeg: Vec<u8>,
        cdp_session_id: i64,
    },
    AddressChange {
        url: String,
        title: String,
    },
    StatusChange {
        message: String,
    },
    Load {
        url: String,
        title: String,
        error: Option<String>,
    },
    Console {
        severity: u8,
        source: String,
        line: i64,
        message: String,
    },
    Copy {
        content: String,
    },
}

#[derive(Default)]
struct Frames {
    latest: Mutex<Option<InteractiveEvent>>,
    ready: Notify,
}

impl Frames {
    fn replace(&self, event: Option<InteractiveEvent>) -> Option<InteractiveEvent> {
        std::mem::replace(
            &mut *self
                .latest
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner),
            event,
        )
    }
}

pub(super) struct Output {
    control: mpsc::Sender<InteractiveEvent>,
    frames: Arc<Frames>,
}

pub struct InteractiveEvents {
    control: mpsc::Receiver<InteractiveEvent>,
    frames: Arc<Frames>,
    closed: CancellationToken,
}

impl InteractiveEvents {
    pub async fn recv(&mut self) -> Option<InteractiveEvent> {
        loop {
            tokio::select! {
                biased;
                () = self.closed.cancelled() => return None,
                event = self.control.recv() => return event,
                () = self.frames.ready.notified() => {
                    if let Some(frame) = self.frames.replace(None) {
                        return Some(frame);
                    }
                }
            }
        }
    }
}

pub struct InteractiveSession(Session);

impl CdpWebView {
    pub async fn open_interactive(
        &self,
        width: u32,
        height: u32,
    ) -> Result<(InteractiveSession, InteractiveEvents)> {
        let (control, rx) = mpsc::channel(256);
        let frames = Arc::new(Frames::default());
        let session = self
            .create(
                OpenOptions::default().viewport(width, height).timeout_ms(0),
                Some(Output {
                    control,
                    frames: Arc::clone(&frames),
                }),
            )
            .await?;
        let events = InteractiveEvents {
            control: rx,
            frames,
            closed: session.tab.closed.clone(),
        };
        Ok((InteractiveSession(session), events))
    }
}

impl Tab {
    pub async fn resize(&self, width: u32, height: u32) -> Result<()> {
        self.call(
            "Emulation.setDeviceMetricsOverride",
            json!({"width":width,"height":height,"deviceScaleFactor":1,"mobile":false}),
        )
        .await?;
        Ok(())
    }

    async fn emit(&self, event: InteractiveEvent) {
        if let Some(output) = &self.interactive {
            let send = tokio::time::timeout(
                std::time::Duration::from_secs(10),
                output.control.send(event),
            );
            tokio::select! {
                () = self.closed.cancelled() => {},
                result = send => if !matches!(result,Ok(Ok(()))) { self.closed.cancel(); }
            }
        }
    }

    pub async fn status(&self, message: String) {
        self.emit(InteractiveEvent::StatusChange { message }).await;
    }

    async fn ack(&self, id: i64) -> Result<()> {
        self.call("Page.screencastFrameAck", json!({"sessionId":id}))
            .await?;
        Ok(())
    }

    pub async fn interactive_event(&self, method: &str, p: &Value) {
        match method {
            "Page.screencastFrame" => {
                if let Some(id) = p["sessionId"].as_i64() {
                    let jpeg = p["data"].as_str().and_then(|s| STANDARD.decode(s).ok());
                    if let (Some(output), Some(jpeg)) = (&self.interactive, jpeg) {
                        let old = output.frames.replace(Some(InteractiveEvent::Frame {
                            jpeg,
                            cdp_session_id: id,
                        }));
                        output.frames.ready.notify_one();
                        if let Some(InteractiveEvent::Frame { cdp_session_id, .. }) = old {
                            let _ = self.ack(cdp_session_id).await;
                        }
                    } else {
                        let _ = self.ack(id).await;
                    }
                }
            }
            "Page.frameStartedLoading" if p["frameId"] == self.target => {
                self.status("Loading".to_owned()).await;
            }
            "Page.frameNavigated" if p["frame"]["id"] == self.target => {
                self.emit(InteractiveEvent::AddressChange {
                    url: p["frame"]["url"].as_str().unwrap_or_default().to_owned(),
                    title: String::new(),
                })
                .await;
            }
            "Page.loadEventFired" | "Page.navigatedWithinDocument" => {
                let url = self.text("location.href").await.unwrap_or_default();
                let title = self.text("document.title").await.unwrap_or_default();
                self.emit(InteractiveEvent::AddressChange {
                    url: url.clone(),
                    title: title.clone(),
                })
                .await;
                self.status(String::new()).await;
                let error = self.sync().await.err().map(|err| err.to_string());
                self.emit(InteractiveEvent::Load { url, title, error })
                    .await;
            }
            "Runtime.consoleAPICalled" => {
                let frame = &p["stackTrace"]["callFrames"][0];
                let message = p["args"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|arg| {
                        arg["value"]
                            .as_str()
                            .or_else(|| arg["description"].as_str())
                            .map_or_else(|| arg["value"].to_string(), str::to_owned)
                    })
                    .collect::<Vec<_>>()
                    .join(" ");
                self.emit(InteractiveEvent::Console {
                    severity: match p["type"].as_str() {
                        Some("error" | "assert") => 4,
                        Some("warning") => 3,
                        _ => 2,
                    },
                    source: frame["url"].as_str().unwrap_or_default().to_owned(),
                    line: frame["lineNumber"].as_i64().unwrap_or_default() + 1,
                    message,
                })
                .await;
            }
            _ => {}
        }
    }
}

impl InteractiveSession {
    pub async fn closed(&self) {
        self.0.tab.closed.cancelled().await;
    }

    pub async fn load_url(&self, url: &str) -> Result<()> {
        let result = self.0.tab.navigate(url, &[], WaitUntil::Load, None).await;
        if let Err(err) = &result {
            self.0
                .tab
                .emit(InteractiveEvent::Load {
                    url: url.to_owned(),
                    title: String::new(),
                    error: Some(err.to_string()),
                })
                .await;
        }
        result
    }

    pub async fn resize(&self, width: u32, height: u32) -> Result<()> {
        self.0.tab.resize(width, height).await
    }
    pub async fn ack_frame(&self, cdp_session_id: i64) -> Result<()> {
        self.0.tab.ack(cdp_session_id).await
    }

    pub async fn dispatch_mouse(
        &self,
        event_type: &str,
        x: f64,
        y: f64,
        button: i32,
        modifiers: u8,
    ) -> Result<()> {
        let kind = match event_type {
            "mousedown" => "mousePressed",
            "mouseup" => "mouseReleased",
            "mousemove" => "mouseMoved",
            _ => return Err(WebViewError::Protocol("Unknown mouse event".to_owned())),
        };
        let button = match button {
            0 if kind != "mouseMoved" => "left",
            1 => "middle",
            2 => "right",
            _ => "none",
        };
        self.0.tab.call("Input.dispatchMouseEvent",json!({"type":kind,"x":x,"y":y,"button":button,"modifiers":modifiers,"clickCount":u8::from(kind!="mouseMoved")})).await?;
        Ok(())
    }

    pub async fn dispatch_wheel(
        &self,
        x: f64,
        y: f64,
        delta_x: f64,
        delta_y: f64,
        modifiers: u8,
    ) -> Result<()> {
        self.0.tab.call("Input.dispatchMouseEvent",json!({"type":"mouseWheel","x":x,"y":y,"deltaX":delta_x,"deltaY":delta_y,"modifiers":modifiers})).await?;
        Ok(())
    }

    pub async fn dispatch_key(&self, event_type: &str, key: &str, modifiers: u8) -> Result<()> {
        let kind = match event_type {
            "keydown" => "keyDown",
            "keyup" => "keyUp",
            _ => return Err(WebViewError::Protocol("Unknown keyboard event".to_owned())),
        };
        let code = match key {
            "Backspace" => 8,
            "Tab" => 9,
            "Enter" => 13,
            "Escape" => 27,
            "PageUp" => 33,
            "PageDown" => 34,
            "End" => 35,
            "Home" => 36,
            "ArrowLeft" => 37,
            "ArrowUp" => 38,
            "ArrowRight" => 39,
            "ArrowDown" => 40,
            "Delete" => 46,
            _ if key.len() == 1 => u32::from(key.as_bytes()[0].to_ascii_uppercase()),
            _ => 0,
        };
        let text = if kind == "keyDown" && matches!(modifiers, 0 | 8) {
            match key {
                "Enter" => "\r",
                _ if key.chars().count() == 1 => key,
                _ => "",
            }
        } else {
            ""
        };
        self.0.tab.call("Input.dispatchKeyEvent",json!({"type":kind,"key":key,"text":text,"windowsVirtualKeyCode":code,"modifiers":modifiers})).await?;
        Ok(())
    }

    pub async fn paste(&self, text: &str) -> Result<()> {
        self.0
            .tab
            .call("Input.insertText", json!({"text":text}))
            .await?;
        Ok(())
    }

    pub async fn copy(&self) -> Result<()> {
        let content = self.0.tab.text("(()=>{const e=document.activeElement;return e?.selectionStart!=null?e.value.slice(e.selectionStart,e.selectionEnd):String(window.getSelection())})()").await?;
        self.0.tab.emit(InteractiveEvent::Copy { content }).await;
        Ok(())
    }

    pub async fn close(&self) -> Result<()> {
        self.0.shutdown().await
    }
}
