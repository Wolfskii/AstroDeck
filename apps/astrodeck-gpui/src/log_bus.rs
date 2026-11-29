//! Local WebSocket stream for GPUI activity entries.

use futures_util::{SinkExt, StreamExt};
use serde::Serialize;
use std::sync::OnceLock;
use tokio::net::TcpListener;
use tokio::sync::broadcast;
use tokio_tungstenite::{accept_async, tungstenite::Message};

#[derive(Serialize)]
struct LogEntry<'a> {
    level: &'a str,
    message: &'a str,
    timestamp: &'a str,
    source: &'static str,
}

static LOG_BUS: OnceLock<broadcast::Sender<String>> = OnceLock::new();

fn sender() -> &'static broadcast::Sender<String> {
    LOG_BUS.get_or_init(|| broadcast::channel(256).0)
}

pub fn broadcast(timestamp: &str, level: &str, message: &str) {
    let entry = LogEntry {
        level: if level == "ERROR" { "error" } else { "info" },
        message,
        timestamp,
        source: "GPUI",
    };
    if let Ok(payload) = serde_json::to_string(&entry) {
        let _ = sender().send(payload);
    }
}

pub fn start() {
    std::thread::Builder::new()
        .name("astrodeck-gpui-log-bus".into())
        .spawn(|| {
            let runtime = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(runtime) => runtime,
                Err(error) => {
                    eprintln!("Could not start GPUI log bus runtime: {error}");
                    return;
                }
            };
            runtime.block_on(run_server());
        })
        .expect("could not start GPUI log bus thread");
}

async fn run_server() {
    let port = std::env::var("WEBSOCKET_PORT")
        .ok()
        .and_then(|value| value.parse::<u16>().ok())
        .unwrap_or(3211);
    let address = format!("127.0.0.1:{port}");

    loop {
        match TcpListener::bind(&address).await {
            Ok(listener) => {
                eprintln!("GPUI log bus listening on ws://{address}");
                loop {
                    match listener.accept().await {
                        Ok((stream, _)) => {
                            let receiver = sender().subscribe();
                            tokio::spawn(handle_client(stream, receiver));
                        }
                        Err(error) => eprintln!("GPUI log bus accept failed: {error}"),
                    }
                }
            }
            Err(error) => {
                eprintln!("Could not bind GPUI log bus on {address}: {error}");
                tokio::time::sleep(std::time::Duration::from_secs(5)).await;
            }
        }
    }
}

async fn handle_client(stream: tokio::net::TcpStream, mut receiver: broadcast::Receiver<String>) {
    let socket = match accept_async(stream).await {
        Ok(socket) => socket,
        Err(error) => {
            eprintln!("GPUI log bus WebSocket handshake failed: {error}");
            return;
        }
    };
    let (mut sender, mut incoming) = socket.split();
    loop {
        tokio::select! {
            entry = receiver.recv() => match entry {
                Ok(entry) => {
                    if sender.send(Message::Text(entry.into())).await.is_err() {
                        break;
                    }
                }
                Err(broadcast::error::RecvError::Closed) => break,
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
            },
            message = incoming.next() => match message {
                Some(Ok(Message::Ping(payload))) => {
                    if sender.send(Message::Pong(payload)).await.is_err() {
                        break;
                    }
                }
                Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                Some(Ok(_)) => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::LogEntry;

    #[test]
    fn log_entry_matches_the_tauri_browser_contract() {
        let entry = LogEntry {
            level: "info",
            message: "Opened Home",
            timestamp: "12:34:56",
            source: "GPUI",
        };
        let value: serde_json::Value = serde_json::to_value(entry).unwrap();
        assert_eq!(value["level"], "info");
        assert_eq!(value["message"], "Opened Home");
        assert_eq!(value["timestamp"], "12:34:56");
        assert_eq!(value["source"], "GPUI");
    }
}
