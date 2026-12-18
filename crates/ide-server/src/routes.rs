use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use axum::Router;
use axum::body::Bytes;
use axum::extract::ws::{Message, WebSocket};
use axum::extract::{DefaultBodyLimit, Path, Query, Request, State, WebSocketUpgrade};
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use ide_core::protocol::{Error, Request as IdeRequest, Result};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::{broadcast, mpsc};

use crate::{App, assets};

/// Limite di un messaggio: un documento intero può essere ripristinato.
const MAX_MESSAGE: usize = 32 * 1024 * 1024;
const MAX_UPLOAD: usize = 256 * 1024 * 1024;

pub fn router(app: Arc<App>) -> Router {
    let private = Router::new()
        .route("/ws", get(websocket))
        .route("/upload", post(upload).layer(DefaultBodyLimit::max(MAX_UPLOAD)))
        .route("/file", get(file))
        .route("/export/{format}", get(export))
        .route_layer(middleware::from_fn_with_state(app.clone(), require_token));
    Router::new()
        .merge(private)
        .fallback(assets::serve)
        .layer(middleware::from_fn_with_state(app.clone(), require_local))
        .with_state(app)
}

/// Difende da pagine web estranee: DNS rebinding (`Host`) e richieste
/// cross-origin (`Origin`).
async fn require_local(State(app): State<Arc<App>>, request: Request, next: Next) -> Response {
    if !is_local(request.headers(), app.port) {
        return (StatusCode::FORBIDDEN, "origine non consentita").into_response();
    }
    next.run(request).await
}

fn is_local(headers: &HeaderMap, port: u16) -> bool {
    let allowed = [format!("127.0.0.1:{port}"), format!("localhost:{port}")];
    let header = |name| headers.get(name).and_then(|v| v.to_str().ok());
    let host_ok = header(header::HOST).is_some_and(|h| allowed.iter().any(|a| a == h));
    let origin_ok = header(header::ORIGIN).is_none_or(|origin| {
        origin.strip_prefix("http://").is_some_and(|h| allowed.iter().any(|a| a == h))
    });
    host_ok && origin_ok
}

#[derive(Deserialize)]
struct Auth {
    token: String,
}

async fn require_token(
    State(app): State<Arc<App>>,
    Query(auth): Query<Auth>,
    request: Request,
    next: Next,
) -> Response {
    if auth.token != app.token {
        return (StatusCode::UNAUTHORIZED, "token non valido").into_response();
    }
    next.run(request).await
}

async fn websocket(State(app): State<Arc<App>>, upgrade: WebSocketUpgrade) -> Response {
    upgrade
        .max_message_size(MAX_MESSAGE)
        .max_frame_size(MAX_MESSAGE)
        .on_upgrade(move |socket| session(app, socket))
}

#[derive(Deserialize)]
struct UploadQuery {
    path: String,
    #[serde(default)]
    overwrite: bool,
}

fn http_error(error: Error) -> Response {
    let status = match error.code {
        "not-found" => StatusCode::NOT_FOUND,
        "exists" | "conflict" => StatusCode::CONFLICT,
        _ => StatusCode::BAD_REQUEST,
    };
    (status, error.message).into_response()
}

async fn upload(
    State(app): State<Arc<App>>,
    Query(query): Query<UploadQuery>,
    data: Bytes,
) -> Response {
    let work = move || app.engine.upload(&query.path, &data, query.overwrite);
    match tokio::task::spawn_blocking(work).await {
        Ok(Ok(())) => StatusCode::NO_CONTENT.into_response(),
        Ok(Err(error)) => http_error(error),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

#[derive(Deserialize)]
struct FileQuery {
    path: String,
}

async fn file(State(app): State<Arc<App>>, Query(query): Query<FileQuery>) -> Response {
    let mime = mime_guess::from_path(&query.path).first_or_octet_stream();
    let work = move || app.engine.read_file(&query.path);
    match tokio::task::spawn_blocking(work).await {
        Ok(Ok(data)) => (
            [
                (header::CONTENT_TYPE, mime.as_ref()),
                // Un SVG o HTML del progetto, aperto direttamente, non deve
                // poter eseguire script con l'origine dell'IDE.
                (header::CONTENT_SECURITY_POLICY, "sandbox"),
                (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
            ],
            data,
        )
            .into_response(),
        Ok(Err(error)) => http_error(error),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

#[derive(Deserialize)]
struct ExportQuery {
    /// Indice da 0, per PNG e SVG.
    #[serde(default)]
    page: usize,
}

async fn export(
    State(app): State<Arc<App>>,
    Path(format): Path<String>,
    Query(query): Query<ExportQuery>,
) -> Response {
    let mime = mime_guess::from_ext(&format).first_or_octet_stream();
    let work = move || app.engine.export(&format, query.page);
    match tokio::task::spawn_blocking(work).await {
        Ok(Ok((name, data))) => {
            // Il nome arriva dal filesystem: niente virgolette o controlli.
            let name: String =
                name.chars().map(|c| if c == '"' || c.is_control() { '_' } else { c }).collect();
            (
                [
                    (header::CONTENT_TYPE, mime.as_ref().to_string()),
                    (
                        header::CONTENT_DISPOSITION,
                        format!("attachment; filename*=UTF-8''{}", encode(&name)),
                    ),
                    (header::CONTENT_SECURITY_POLICY, "sandbox".to_string()),
                ],
                data,
            )
                .into_response()
        }
        Ok(Err(error)) => http_error(error),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

/// Codifica percentuale secondo RFC 5987.
fn encode(name: &str) -> String {
    name.bytes()
        .map(|b| match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'.' | b'-' | b'_' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

fn response(id: u64, result: Result<Value>) -> String {
    match result {
        Ok(result) => json!({ "id": id, "result": result }),
        Err(error) => json!({ "id": id, "error": error }),
    }
    .to_string()
}

async fn session(app: Arc<App>, mut socket: WebSocket) {
    let mut events = app.events.subscribe();
    let (replies_tx, mut replies) = mpsc::unbounded_channel::<String>();
    loop {
        tokio::select! {
            message = socket.recv() => {
                let Some(Ok(message)) = message else { break };
                let Message::Text(text) = message else { continue };
                let Ok(request) = serde_json::from_str::<IdeRequest>(&text) else { continue };
                dispatch(&app, request, replies_tx.clone()).await;
            }
            Some(reply) = replies.recv() => {
                if socket.send(Message::Text(reply.into())).await.is_err() { break }
            }
            event = events.recv() => match event {
                Ok(event) => {
                    if socket.send(Message::Text(event.into())).await.is_err() { break }
                }
                // Client troppo lento: si riconnette e si risincronizza.
                Err(broadcast::error::RecvError::Lagged(_)) => break,
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    }
}

/// Le modifiche di stato avvengono in ordine di arrivo (si attende `handle`);
/// il calcolo restante gira in parallelo.
async fn dispatch(app: &Arc<App>, request: IdeRequest, replies: mpsc::UnboundedSender<String>) {
    let IdeRequest { id, method, params } = request;
    let handler = app.clone();
    let prepared = tokio::task::spawn_blocking(move || handler.engine.handle(&method, params))
        .await
        .unwrap_or_else(|_| Err(Error::new("internal", "errore interno")));
    match prepared {
        Ok(work) => {
            tokio::task::spawn_blocking(move || {
                // Il client deve ricevere una risposta anche in caso di panic.
                let result = catch_unwind(AssertUnwindSafe(work))
                    .unwrap_or_else(|_| Err(Error::new("internal", "errore interno")));
                let _ = replies.send(response(id, result));
            });
        }
        Err(error) => {
            let _ = replies.send(response(id, Err(error)));
        }
    }
}
