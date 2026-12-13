//! Debug-only IPC bridge so the UI can run in a normal browser tab
//! (http://127.0.0.1:1420) against the real backend, for screenshots and
//! visual review. Each request is fed through Tauri's own dispatch
//! (`Webview::on_message` on the main webview), so capabilities and the
//! role ACL apply exactly as they do in the app window.
//!
//! Compiled out of release builds (`cfg(debug_assertions)` in lib.rs) and only
//! started when `PKB_BROWSER_BRIDGE=1` (`pnpm tauri:dev:browser`). Binds
//! loopback and rejects any Origin other than the Vite dev server, so another
//! site open in the same browser cannot drive it.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc;
use std::time::Duration;

use tauri::ipc::{CallbackFn, InvokeBody, InvokeResponse, InvokeResponseBody};
use tauri::webview::InvokeRequest;
use tauri::{AppHandle, Manager};

const PORT: u16 = 1422;
const ORIGINS: [&str; 2] = ["http://127.0.0.1:1420", "http://localhost:1420"];
/// Must match `build.devUrl` so Tauri treats the request as a local origin.
const DEV_URL: &str = "http://localhost:1420";

pub fn start(app: AppHandle) {
    if std::env::var("PKB_BROWSER_BRIDGE").as_deref() != Ok("1") {
        return;
    }
    let listener = match TcpListener::bind(("127.0.0.1", PORT)) {
        Ok(l) => l,
        Err(e) => {
            log::error!("[dev-bridge] bind 127.0.0.1:{PORT}: {e}");
            return;
        }
    };
    log::warn!("[dev-bridge] browser IPC bridge listening on 127.0.0.1:{PORT}");
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let app = app.clone();
            std::thread::spawn(move || {
                if let Err(e) = handle(&app, stream) {
                    log::warn!("[dev-bridge] {e}");
                }
            });
        }
    });
}

fn handle(app: &AppHandle, mut stream: TcpStream) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut request_line = String::new();
    reader.read_line(&mut request_line)?;
    let (mut len, mut origin) = (0usize, String::new());
    loop {
        let mut header = String::new();
        reader.read_line(&mut header)?;
        let header = header.trim_end();
        if header.is_empty() {
            break;
        }
        if let Some((k, v)) = header.split_once(':') {
            match k.trim().to_ascii_lowercase().as_str() {
                "content-length" => len = v.trim().parse().unwrap_or(0),
                "origin" => origin = v.trim().to_string(),
                _ => {}
            }
        }
    }
    if !request_line.starts_with("POST ") || !ORIGINS.contains(&origin.as_str()) {
        return respond(&mut stream, "403 Forbidden", "", "text/plain", b"");
    }
    let mut body = vec![0; len];
    reader.read_exact(&mut body)?;
    let Ok(mut msg) = serde_json::from_slice::<serde_json::Value>(&body) else {
        return respond(&mut stream, "400 Bad Request", &origin, "text/plain", b"");
    };
    let cmd = msg["cmd"].as_str().unwrap_or_default().to_string();
    let args = match msg["args"].take() {
        serde_json::Value::Null => serde_json::json!({}),
        a => a,
    };

    let Some(window) = app.get_webview_window("main") else {
        return respond(
            &mut stream,
            "503 Service Unavailable",
            &origin,
            "text/plain",
            b"",
        );
    };
    let webview = window.as_ref().clone();
    let request = InvokeRequest {
        cmd,
        callback: CallbackFn(0),
        error: CallbackFn(1),
        url: DEV_URL.parse().expect("static dev url"),
        body: InvokeBody::Json(args),
        headers: Default::default(),
        invoke_key: app.invoke_key().to_string(),
    };
    let (tx, rx) = mpsc::channel();
    // Sync commands run on the thread that dispatches them; the webview runs
    // them on the main thread, so do the same.
    let dispatched = app.run_on_main_thread(move || {
        webview.on_message(
            request,
            Box::new(move |_, _, response, _, _| {
                let _ = tx.send(response);
            }),
        );
    });
    if dispatched.is_err() {
        return respond(
            &mut stream,
            "503 Service Unavailable",
            &origin,
            "text/plain",
            b"",
        );
    }
    match rx.recv_timeout(Duration::from_secs(300)) {
        Ok(InvokeResponse::Ok(InvokeResponseBody::Json(json))) => respond(
            &mut stream,
            "200 OK",
            &origin,
            "application/json",
            json.as_bytes(),
        ),
        Ok(InvokeResponse::Ok(InvokeResponseBody::Raw(bytes))) => respond(
            &mut stream,
            "200 OK",
            &origin,
            "application/octet-stream",
            &bytes,
        ),
        Ok(InvokeResponse::Err(err)) => respond(
            &mut stream,
            "500 Internal Server Error",
            &origin,
            "application/json",
            err.0.to_string().as_bytes(),
        ),
        Err(_) => respond(
            &mut stream,
            "504 Gateway Timeout",
            &origin,
            "text/plain",
            b"",
        ),
    }
}

fn respond(
    stream: &mut TcpStream,
    status: &str,
    origin: &str,
    content_type: &str,
    body: &[u8],
) -> std::io::Result<()> {
    write!(
        stream,
        "HTTP/1.1 {status}\r\nAccess-Control-Allow-Origin: {origin}\r\nVary: Origin\r\n\
         Content-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    stream.write_all(body)
}
