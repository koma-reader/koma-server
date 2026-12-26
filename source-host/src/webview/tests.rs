use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use super::{CdpWebView, InteractiveEvent, WebViewConfig};
use crate::HostHttp;
use axum::{Router, http::HeaderMap, response::Html, routing::get};
use suwayomi_source_api::{Http, InterceptRule, OpenOptions, Request, WaitUntil, WebView};
use tokio::time::{sleep, timeout};

async fn fixture(hits: Arc<AtomicUsize>) -> String {
    let router = Router::new()
        .route("/seed",get(|| async { ([("set-cookie","host=yes; Path=/; HttpOnly")],"ok") }))
        .route("/echo",get(|headers:HeaderMap| async move {
            let value = |key:&str| headers.get(key).and_then(|v|v.to_str().ok()).unwrap_or_default();
            format!("{}|{}",value("user-agent"),value("cookie"))
        }))
        .route("/worker.js",get(|| async { ([("content-type","text/javascript")],"fetch('/blocked').then(()=>postMessage('escaped')).catch(()=>postMessage('blocked'))") }))
        .route("/redirect",get(|headers: HeaderMap| async move {
            let host = headers["host"].to_str().unwrap().replace("127.0.0.1","localhost");
            axum::response::Redirect::temporary(&format!("http://{host}/echo"))
        }))
        .route("/page",get(|| async { Html("<title>Reader</title><input id='reader'><script>document.cookie='chrome=yes;path=/';fetch('/echo').then(r=>r.text()).then(t=>window.received=t);fetch('/blocked').catch(()=>{});</script>") }))
        .route("/blocked",get(move || async move { hits.fetch_add(1,Ordering::Relaxed); "unexpected" }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, router).await.unwrap();
    });
    format!("http://{addr}")
}

#[tokio::test]
async fn http_persists_and_clears_live_cookies_and_agents() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("state/cookies.json");
    let base = fixture(Arc::default()).await;
    let open = || HostHttp::with_persistence("default", None, Some(path.clone())).unwrap();
    let http = open();
    http.send(Request::get(format!("{base}/seed")))
        .await
        .unwrap();
    http.import_user_agent("127.0.0.1", "override").unwrap();
    assert_eq!(http.cookies().len(), 1);
    let http = open();
    assert!(http.cookies()[0].http_only);
    let echo = || http.send(Request::get(format!("{base}/echo")));
    assert_eq!(echo().await.unwrap().text(), "override|host=yes");
    http.clear_cookies().unwrap();
    assert!(!path.exists());
    assert_eq!(echo().await.unwrap().text(), "default|");
}

#[tokio::test]
async fn disabled_does_not_start_browser() {
    let view = CdpWebView::new(
        WebViewConfig::default(),
        Arc::new(HostHttp::new("default").unwrap()),
    );
    assert!(view.open(OpenOptions::default()).await.is_err());
    assert!(!view.browser.running().await);
}

#[tokio::test]
#[ignore = "requires a local Chromium browser"]
async fn webview_live() {
    let dir = tempfile::tempdir().unwrap();
    let hits = Arc::new(AtomicUsize::new(0));
    let base = fixture(Arc::clone(&hits)).await;
    let http = Arc::new(
        HostHttp::with_persistence("default", None, Some(dir.path().join("cookies.json"))).unwrap(),
    );
    http.send(Request::get(format!("{base}/seed")))
        .await
        .unwrap();
    let config = WebViewConfig {
        enabled: true,
        allow_private_networks: true,
        idle_timeout: Duration::from_millis(350),
        max_concurrent_tabs: 1,
        profile_dir: Some(dir.path().join("chrome")),
        default_timeout: Duration::from_secs(10),
        ..WebViewConfig::default()
    };
    let view = CdpWebView::new(config, Arc::clone(&http));
    assert!(!view.browser.running().await);
    let session = view
        .open(
            OpenOptions::default()
                .user_agent("Reader")
                .timeout_ms(10_000),
        )
        .await
        .unwrap();
    session.add_init_script("window.initial=42").await.unwrap();
    session
        .add_intercept_rule(InterceptRule::capture_body_regex("/echo$"))
        .await
        .unwrap();
    session
        .add_intercept_rule(InterceptRule::block_substring("/blocked"))
        .await
        .unwrap();
    let page = format!("{base}/page");
    session
        .goto(&page, &[], WaitUntil::NetworkIdle)
        .await
        .unwrap();
    verify_capture(session.as_ref()).await;
    let echo = http
        .send(Request::get(format!("{base}/echo")))
        .await
        .unwrap();
    assert!(echo.text().starts_with("Reader|") && echo.text().contains("chrome=yes"));
    session
        .eval_js("document.cookie='chrome=; Max-Age=0; path=/'")
        .await
        .unwrap();
    session.cookies(None).await.unwrap();
    assert!(!http.cookies().iter().any(|item| item.name == "chrome"));
    verify_html(session.as_ref(), &base).await;
    let origin = format!("{base}/blocked-origin");
    assert_eq!(hits.load(Ordering::Relaxed), 0);
    assert!(session.goto(&origin, &[], WaitUntil::Load).await.is_err());
    session.close().await.unwrap();
    drop(view.open(OpenOptions::default()).await.unwrap());
    interactive(&view, &page).await;
    timeout(Duration::from_secs(8), async {
        while view.browser.running().await {
            sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .unwrap();
    view.clear_profile().await.unwrap();
    assert!(!dir.path().join("chrome").exists());
}

async fn interactive(view: &CdpWebView, page: &str) {
    let (session, mut events) = view.open_interactive(640, 480).await.unwrap();
    session.load_url(page).await.unwrap();
    timeout(Duration::from_secs(5), async {
        let mut frame = false;
        let mut loaded = false;
        while !(frame && loaded) {
            match events.recv().await.unwrap() {
                InteractiveEvent::Frame {
                    jpeg,
                    cdp_session_id,
                } => {
                    assert!(jpeg.starts_with(&[0xff, 0xd8]));
                    session.ack_frame(cdp_session_id).await.unwrap();
                    frame = true;
                }
                InteractiveEvent::Load {
                    url,
                    title,
                    error: None,
                } if url == page && title == "Reader" => loaded = true,
                _ => {}
            }
        }
    })
    .await
    .unwrap();
    session.resize(650, 490).await.unwrap();
    session
        .dispatch_mouse("mousedown", 20.0, 15.0, 0, 0)
        .await
        .unwrap();
    session
        .dispatch_mouse("mouseup", 20.0, 15.0, 0, 0)
        .await
        .unwrap();
    session.paste("reader").await.unwrap();
    session.dispatch_key("keydown", "a", 2).await.unwrap();
    session.dispatch_key("keyup", "a", 2).await.unwrap();
    session.copy().await.unwrap();
    timeout(Duration::from_secs(2), async {
        loop {
            if let InteractiveEvent::Copy { content } = events.recv().await.unwrap() {
                assert_eq!(content, "reader");
                break;
            }
        }
    })
    .await
    .unwrap();
    session.close().await.unwrap();
}

async fn verify_html(session: &dyn suwayomi_source_api::WebViewSession, base: &str) {
    session
        .load_html(
            &format!("{base}/local"),
            "<script>localStorage.setItem('key','works')</script><b>hello</b>",
        )
        .await
        .unwrap();
    assert_eq!(
        session.current_url().await.unwrap(),
        format!("{base}/local")
    );
    assert_eq!(
        session.eval_js("location.origin").await.unwrap(),
        format!("\"{base}\"")
    );
    assert_eq!(
        session
            .eval_js("localStorage.getItem('key')")
            .await
            .unwrap(),
        "\"works\""
    );
    assert!(session.html().await.unwrap().contains("hello"));
}

#[tokio::test]
#[ignore = "requires WASM_WEBVIEW_COMPONENT"]
async fn wasm_webview_component() {
    let path = std::path::PathBuf::from(std::env::var_os("WASM_WEBVIEW_COMPONENT").unwrap());
    let http = Arc::new(HostHttp::new("Reader").unwrap());
    let view = CdpWebView::new(WebViewConfig::default(), Arc::clone(&http));
    let registry = crate::SourceRegistry::<crate::WasmSource>::new();
    registry
        .set_wasm_webview(http, Arc::new(view), None)
        .unwrap();
    let loaded = crate::load_wasm_files(&registry, vec![path]).await.unwrap();
    assert_eq!(loaded.len(), 1);
    assert!(!registry.is_empty());
}

async fn verify_capture(session: &dyn suwayomi_source_api::WebViewSession) {
    assert_eq!(
        session
            .eval_js("Promise.resolve(window.initial)")
            .await
            .unwrap(),
        "42"
    );
    session.wait_for_selector("#reader", 1000).await.unwrap();
    assert!(
        session
            .wait_for_js("window.received", 1000)
            .await
            .unwrap()
            .contains("host=yes")
    );
    assert_eq!(
        session
            .wait_for_request(Some("/page"), None, 1000)
            .await
            .unwrap()
            .method,
        "GET"
    );
    let captured = session
        .wait_for_request(Some("/echo"), None, 1000)
        .await
        .unwrap();
    assert_eq!(captured.status, Some(200));
    assert!(
        String::from_utf8(captured.response_body.unwrap())
            .unwrap()
            .contains("Reader|")
    );
}

#[tokio::test]
async fn reset_rejects_stale_browser_writes() {
    let http = Arc::new(HostHttp::new("test").unwrap());
    let view = CdpWebView::new(WebViewConfig::default(), Arc::clone(&http));
    let generation = http.generation();
    let base = fixture(Arc::default()).await;
    http.send(Request::get(format!("{base}/seed")))
        .await
        .unwrap();
    let cookies = http.cookies();
    assert_eq!(cookies.len(), 1);
    view.clear_profile().await.unwrap();
    http.sync_cookies(generation, &cookies).unwrap();
    http.sync_agent(generation, "127.0.0.1", "stale", true)
        .unwrap();
    assert_eq!(http.cookies().len(), 0);
    assert_eq!(http.user_agent_for_host("127.0.0.1"), "test");
}

#[tokio::test]
#[ignore = "requires a local Chromium browser"]
async fn webview_live_disable_and_reset_cancel_open_tabs() {
    let http = Arc::new(HostHttp::new("test").unwrap());
    let view = CdpWebView::new(
        WebViewConfig {
            enabled: true,
            max_concurrent_tabs: 1,
            ..WebViewConfig::default()
        },
        http,
    );
    let session = view.open(OpenOptions::default()).await.unwrap();
    assert!(session.cookies(Some("http://127.0.0.1/")).await.is_err());
    let waiting = session.wait_for_request(None, None, u32::MAX);
    let disable = async {
        sleep(Duration::from_millis(25)).await;
        view.set_enabled(false);
        view.set_enabled(true);
    };
    let (result, ()) = timeout(Duration::from_secs(2), async {
        tokio::join!(waiting, disable)
    })
    .await
    .unwrap();
    assert!(result.is_err());
    assert!(session.html().await.is_err());
    assert!(session.eval_js("1").await.is_err());
    assert!(session.captured_requests().await.is_err());
    assert!(session.cookies(None).await.is_err());
    let (_session, mut events) = view.open_interactive(640, 480).await.unwrap();
    view.clear_profile().await.unwrap();
    assert!(
        timeout(Duration::from_secs(1), events.recv())
            .await
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
#[ignore = "requires a local Chromium browser"]
async fn webview_live_cookie_updates_and_popups() {
    let hits = Arc::new(AtomicUsize::new(0));
    let base = fixture(Arc::clone(&hits)).await;
    let http = Arc::new(HostHttp::new("test").unwrap());
    let view = CdpWebView::new(
        WebViewConfig {
            enabled: true,
            allow_private_networks: true,
            ..WebViewConfig::default()
        },
        Arc::clone(&http),
    );
    let session = view.open(OpenOptions::default()).await.unwrap();
    http.send(Request::get(format!("{base}/seed")))
        .await
        .unwrap();
    session
        .goto(&format!("{base}/echo"), &[], WaitUntil::Load)
        .await
        .unwrap();
    assert!(session.html().await.unwrap().contains("host=yes"));
    let mut previous = http.cookies();
    previous[0].expires = Some(0);
    http.import_cookies(&previous).unwrap();
    session
        .goto(&format!("{base}/echo"), &[], WaitUntil::Load)
        .await
        .unwrap();
    assert!(!session.html().await.unwrap().contains("host=yes"));
    session
        .eval_js("window.open('/blocked');true")
        .await
        .unwrap();
    sleep(Duration::from_millis(400)).await;
    assert_eq!(hits.load(Ordering::Relaxed), 0);
    http.import_user_agent("localhost", "solver").unwrap();
    session
        .goto(&format!("{base}/redirect"), &[], WaitUntil::Load)
        .await
        .unwrap();
    assert_eq!(http.user_agent_for_host("localhost"), "solver");
    session.close().await.unwrap();
    view.clear_profile().await.unwrap();
}

#[tokio::test]
#[ignore = "requires a local Chromium browser"]
async fn webview_live_child_worker_cannot_bypass_fetch() {
    let hits = Arc::new(AtomicUsize::new(0));
    let base = fixture(Arc::clone(&hits)).await;
    let view = CdpWebView::new(
        WebViewConfig {
            enabled: true,
            allow_private_networks: true,
            ..WebViewConfig::default()
        },
        Arc::new(HostHttp::new("test").unwrap()),
    );
    let session = view.open(OpenOptions::default()).await.unwrap();
    session
        .add_intercept_rule(InterceptRule::block_substring("/blocked"))
        .await
        .unwrap();
    session
        .load_html(
            &format!("{base}/test"),
            "<script>new Worker('/worker.js').onmessage=e=>window.workerResult=e.data</script>",
        )
        .await
        .unwrap();
    let outcome = session.wait_for_js("window.workerResult", 3000).await;
    assert_eq!(hits.load(Ordering::Relaxed), 0);
    assert_eq!(outcome.unwrap(), r#""blocked""#);
    session.close().await.unwrap();
    view.clear_profile().await.unwrap();
}
