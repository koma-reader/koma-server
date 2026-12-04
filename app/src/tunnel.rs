//! Upgrade requests (WebSocket) cannot go through reqwest: they are passed to the original as raw
//! HTTP/1.1, and after a 101 the two connections are spliced together.

use axum::body::Body;
use axum::extract::Request;
use axum::http::{HeaderName, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use hyper_util::rt::TokioIo;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;

const MAX_HEAD: usize = 64 * 1024;

fn bad_gateway(why: &str) -> Response {
    (StatusCode::BAD_GATEWAY, format!("front door: {why}")).into_response()
}

/// Sends `req` to the original at `addr` (host:port) and relays its answer; a 101 becomes a tunnel.
pub async fn tunnel(addr: &str, mut req: Request) -> Response {
    let on_upgrade = hyper::upgrade::on(&mut req);
    let Ok(mut upstream) = TcpStream::connect(addr).await else {
        return bad_gateway("the original did not answer");
    };
    let target = req.uri().path_and_query().map_or("/", |p| p.as_str());
    let mut head = format!("{} {target} HTTP/1.1\r\nhost: {addr}\r\n", req.method());
    for (name, value) in req.headers() {
        if name != header::HOST {
            head.push_str(&format!(
                "{name}: {}\r\n",
                String::from_utf8_lossy(value.as_bytes())
            ));
        }
    }
    head.push_str("\r\n");
    let Ok(body) = axum::body::to_bytes(req.into_body(), MAX_HEAD).await else {
        return bad_gateway("request body too large or unreadable");
    };
    if upstream.write_all(head.as_bytes()).await.is_err()
        || upstream.write_all(&body).await.is_err()
    {
        return bad_gateway("the original closed the connection");
    }

    let mut buf = Vec::new();
    let end = loop {
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break i + 4;
        }
        let mut chunk = [0u8; 8192];
        match upstream.read(&mut chunk).await {
            Ok(0) | Err(_) => return bad_gateway("the original closed the connection"),
            Ok(n) if buf.len() + n <= MAX_HEAD => buf.extend_from_slice(&chunk[..n]),
            Ok(_) => return bad_gateway("response head too large"),
        }
    };
    let text = String::from_utf8_lossy(&buf[..end]).into_owned();
    let mut lines = text.split("\r\n");
    let status = lines
        .next()
        .and_then(|l| l.split(' ').nth(1))
        .and_then(|s| s.parse::<u16>().ok())
        .and_then(|s| StatusCode::from_u16(s).ok());
    let Some(status) = status else {
        return bad_gateway("unreadable status line");
    };
    let mut response = Response::builder().status(status);
    let mut length = None;
    for line in lines.filter(|l| !l.is_empty()) {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let (Ok(name), Ok(value)) = (
            HeaderName::try_from(name.trim()),
            HeaderValue::try_from(value.trim()),
        ) else {
            continue;
        };
        if name == header::CONTENT_LENGTH {
            length = value.to_str().ok().and_then(|v| v.parse::<usize>().ok());
        }
        response = response.header(name, value);
    }
    let mut rest = buf.split_off(end);

    if status == StatusCode::SWITCHING_PROTOCOLS {
        tokio::spawn(async move {
            if let Ok(upgraded) = on_upgrade.await {
                let mut client = TokioIo::new(upgraded);
                if rest.is_empty() || client.write_all(&rest).await.is_ok() {
                    let _ = tokio::io::copy_bidirectional(&mut client, &mut upstream).await;
                }
            }
        });
        return response
            .body(Body::empty())
            .unwrap_or_else(|_| bad_gateway("bad response"));
    }
    // Not upgraded: read the body by its length, or to the end of the connection.
    match length {
        Some(n) => {
            while rest.len() < n {
                let mut chunk = vec![0u8; (n - rest.len()).min(65536)];
                match upstream.read(&mut chunk).await {
                    Ok(0) | Err(_) => break,
                    Ok(k) => rest.extend_from_slice(&chunk[..k]),
                }
            }
            rest.truncate(n);
        }
        None => {
            let _ = upstream.read_to_end(&mut rest).await;
        }
    }
    response
        .body(Body::from(rest))
        .unwrap_or_else(|_| bad_gateway("bad response"))
}
