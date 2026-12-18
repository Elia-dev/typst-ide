//! Server locale: serve il frontend e inoltra i messaggi a `ide-core`.

mod assets;
mod routes;

use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;

use ide_core::{Engine, EngineOptions};
use serde_json::json;
use tokio::sync::broadcast;

const USAGE: &str = "uso: typst-ide [CARTELLA] [--port N] [--no-open]";

pub struct App {
    pub engine: Engine,
    pub events: broadcast::Sender<String>,
    pub token: String,
    pub port: u16,
}

struct Args {
    folder: Option<String>,
    port: u16,
    open: bool,
}

fn parse_args() -> Result<Args, String> {
    let mut args = Args { folder: None, port: 0, open: true };
    let mut iter = std::env::args().skip(1);
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--port" => {
                args.port = iter.next().and_then(|p| p.parse().ok()).ok_or("porta non valida")?;
            }
            "--no-open" => args.open = false,
            "-h" | "--help" => return Err(USAGE.into()),
            other if !other.starts_with('-') => args.folder = Some(other.into()),
            other => return Err(format!("opzione sconosciuta: {other}\n{USAGE}")),
        }
    }
    Ok(args)
}

fn random_token() -> String {
    let mut bytes = [0u8; 24];
    getrandom::fill(&mut bytes).expect("generatore casuale non disponibile");
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn open_browser(url: &str) {
    #[cfg(target_os = "linux")]
    let mut command = std::process::Command::new("xdg-open");
    #[cfg(target_os = "macos")]
    let mut command = std::process::Command::new("open");
    #[cfg(target_os = "windows")]
    let mut command = {
        let mut c = std::process::Command::new("cmd");
        c.args(["/C", "start", ""]);
        c
    };
    command.arg(url);
    command.stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    if let Err(err) = command.spawn() {
        eprintln!("impossibile aprire il browser: {err}");
    }
}

#[tokio::main]
async fn main() {
    let args = match parse_args() {
        Ok(args) => args,
        Err(message) => {
            eprintln!("{message}");
            std::process::exit(2);
        }
    };

    let (events, _) = broadcast::channel::<String>(1024);
    let sink = events.clone();
    let engine = Engine::new(EngineOptions::default(), move |event| {
        // Fallisce solo se non ci sono client collegati.
        let _ = sink.send(serde_json::to_string(&event).expect("evento serializzabile"));
    });
    if let Some(folder) = &args.folder
        && let Err(err) = engine.request("project.open", json!({ "path": folder }))
    {
        eprintln!("impossibile aprire {folder}: {err}");
        std::process::exit(1);
    }

    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, args.port));
    let listener = match tokio::net::TcpListener::bind(addr).await {
        Ok(listener) => listener,
        Err(err) => {
            eprintln!("impossibile ascoltare su {addr}: {err}");
            std::process::exit(1);
        }
    };
    let port = listener.local_addr().expect("indirizzo locale").port();
    // La variabile serve allo sviluppo del frontend e ai test automatici.
    let token = std::env::var("TYPST_IDE_TOKEN").unwrap_or_else(|_| random_token());
    let app = Arc::new(App { engine, events, token: token.clone(), port });

    let url = format!("http://127.0.0.1:{port}/#token={token}");
    println!("Typst IDE in ascolto: {url}");
    if args.open {
        open_browser(&url);
    }

    axum::serve(listener, routes::router(app))
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await
        .expect("errore del server");
}
