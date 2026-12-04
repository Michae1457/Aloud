//! WebSocket handler for real-time events.

use aloud_types::{ConnectionInfo, WsClientMessage, WsEvent, WsServerMessage};
use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        State,
    },
    response::IntoResponse,
};
use futures::{sink::SinkExt, stream::StreamExt};
use std::sync::atomic::{AtomicU64, Ordering};
use tokio::sync::broadcast;
use tracing::{debug, error, info, warn};
use uuid::Uuid;

use crate::state::AppState;

static CONNECTION_COUNTER: AtomicU64 = AtomicU64::new(0);

/// WebSocket upgrade handler.
pub async fn ws_handler(
    ws: WebSocketUpgrade,
    State(state): State<AppState>,
) -> impl IntoResponse {
    ws.on_upgrade(|socket| handle_socket(socket, state))
}

async fn handle_socket(socket: WebSocket, state: AppState) {
    let connection_id = CONNECTION_COUNTER.fetch_add(1, Ordering::SeqCst);
    let conn_uuid = format!("conn_{}", connection_id);

    info!("WebSocket connected: {}", conn_uuid);

    let (mut sender, mut receiver) = socket.split();
    let mut event_rx = state.subscribe_ws();

    let connection_info = ConnectionInfo {
        version: env!("CARGO_PKG_VERSION").to_string(),
        connection_id: conn_uuid.clone(),
    };

    let welcome = WsServerMessage::Event(WsEvent::ConnectionEstablished(connection_info));
    if let Ok(json) = serde_json::to_string(&welcome) {
        let _ = sender.send(Message::Text(json)).await;
    }

    let conn_id = conn_uuid.clone();
    let send_task = tokio::spawn(async move {
        while let Ok(event) = event_rx.recv().await {
            let msg = WsServerMessage::Event(event);
            match serde_json::to_string(&msg) {
                Ok(json) => {
                    if sender.send(Message::Text(json)).await.is_err() {
                        break;
                    }
                }
                Err(e) => {
                    warn!("Failed to serialize WS event: {}", e);
                }
            }
        }
        debug!("Send task ended for {}", conn_id);
    });

    let conn_id = conn_uuid.clone();
    let recv_task = tokio::spawn(async move {
        while let Some(result) = receiver.next().await {
            match result {
                Ok(Message::Text(text)) => {
                    handle_client_message(&text);
                }
                Ok(Message::Ping(data)) => {
                    debug!("Received ping from {}", conn_id);
                }
                Ok(Message::Pong(_)) => {}
                Ok(Message::Close(_)) => {
                    info!("WebSocket closed by client: {}", conn_id);
                    break;
                }
                Ok(Message::Binary(_)) => {
                    warn!("Received binary message from {}, ignoring", conn_id);
                }
                Err(e) => {
                    error!("WebSocket error for {}: {}", conn_id, e);
                    break;
                }
            }
        }
        debug!("Recv task ended for {}", conn_id);
    });

    tokio::select! {
        _ = send_task => {},
        _ = recv_task => {},
    }

    info!("WebSocket disconnected: {}", conn_uuid);
}

fn handle_client_message(text: &str) {
    match serde_json::from_str::<WsClientMessage>(text) {
        Ok(WsClientMessage::Ping { timestamp }) => {
            debug!("Client ping: {}", timestamp);
        }
        Ok(WsClientMessage::Subscribe { events }) => {
            debug!("Client subscribe: {:?}", events);
        }
        Ok(WsClientMessage::Unsubscribe { events }) => {
            debug!("Client unsubscribe: {:?}", events);
        }
        Err(e) => {
            warn!("Failed to parse client message: {}", e);
        }
    }
}
