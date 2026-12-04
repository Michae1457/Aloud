//! Local `/v1` HTTP and WebSocket surface for the file engine.

use crate::engine::{
    AssetRecord, ControlOp, CreateSession, DeckId, FileEngine, HandoffFile, HandoffOfficial,
};
use crate::error::{err_tuple, ok_json, EngineError};
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use futures::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::{json, Value};
use std::net::SocketAddr;
use std::sync::Arc;

pub fn router(engine: Arc<FileEngine>) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/v1/health", get(health))
        .route("/v1/ws", get(ws))
        .route("/v1/playback/layer", get(layer))
        .route("/v1/playback/hand-off/to-file", post(to_file))
        .route("/v1/playback/hand-off/to-official", post(to_official))
        .route("/v1/practice/sessions", post(create_session))
        .route("/v1/practice/sessions/current", get(current_session))
        .route("/v1/practice/sessions/:id", get(get_session))
        .route("/v1/practice/sessions/:id/preserve", post(preserve))
        .route("/v1/practice/sessions/:id/resume", post(resume))
        .route("/v1/practice/sessions/:id/end", post(end_session))
        .route("/v1/practice/sessions/:id/teach-step", post(teach_step))
        .route("/v1/practice/partners", get(partners))
        .route("/v1/practice/recipes", post(save_recipe).get(list_recipes))
        .route("/v1/practice/recipes/:id/replay", post(replay_recipe))
        .route("/v1/practice/recordings", post(recordings))
        .route("/v1/practice/progress", get(progress))
        .route("/v1/engine/state", get(engine_state))
        .route("/v1/engine/decks/:deck/load", post(load_deck))
        .route("/v1/engine/decks/:deck/eject", post(eject_deck))
        .route("/v1/engine/control", post(control))
        .route("/v1/engine/analysis/:file_id", get(analysis))
        .route("/v1/engine/stems/:file_id", post(stems))
        .with_state(engine)
}

pub async fn serve_on(engine: Arc<FileEngine>, addr: &str) -> std::io::Result<SocketAddr> {
    let listener = tokio::net::TcpListener::bind(addr).await?;
    let local = listener.local_addr()?;
    let clock = engine.clone();
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(std::time::Duration::from_millis(20));
        loop {
            tick.tick().await;
            clock.tick_20ms().await;
        }
    });
    let app = router(engine);
    tokio::spawn(async move {
        let _ = axum::serve(listener, app).await;
    });
    Ok(local)
}

async fn health() -> (StatusCode, Json<Value>) {
    ok_json(json!({
        "service": "aloud-file-engine",
        "bufferMs": 10,
    }))
}

async fn ws(
    ws: WebSocketUpgrade,
    State(engine): State<Arc<FileEngine>>,
) -> impl axum::response::IntoResponse {
    ws.on_upgrade(move |socket| handle_socket(socket, engine))
}

async fn handle_socket(socket: WebSocket, engine: Arc<FileEngine>) {
    let (mut sender, mut receiver) = socket.split();
    let mut events = engine.subscribe();
    let outbound = tokio::spawn(async move {
        while let Ok(message) = events.recv().await {
            if sender.send(Message::Text(message)).await.is_err() {
                break;
            }
        }
    });
    while let Some(Ok(message)) = receiver.next().await {
        if let Message::Text(text) = message {
            if let Ok(value) = serde_json::from_str::<Value>(&text) {
                if value.get("type").and_then(|item| item.as_str()) == Some("control") {
                    if let Some(data) = value.get("data") {
                        if let Ok(op) = serde_json::from_value::<ControlOp>(data.clone()) {
                            let _ = engine.control(op).await;
                        }
                    }
                }
            }
        }
    }
    outbound.abort();
}

async fn layer(State(engine): State<Arc<FileEngine>>) -> (StatusCode, Json<Value>) {
    match serde_json::to_value(engine.state().await) {
        Ok(value) => ok_json(value),
        Err(err) => err_tuple(&EngineError::storage(err.to_string())),
    }
}

async fn engine_state(State(engine): State<Arc<FileEngine>>) -> (StatusCode, Json<Value>) {
    layer(State(engine)).await
}

async fn to_file(
    State(engine): State<Arc<FileEngine>>,
    Json(body): Json<HandoffFile>,
) -> (StatusCode, Json<Value>) {
    state_result(engine.handoff_to_file(body).await)
}

async fn to_official(
    State(engine): State<Arc<FileEngine>>,
    Json(body): Json<HandoffOfficial>,
) -> (StatusCode, Json<Value>) {
    state_result(engine.handoff_to_official(body).await)
}

async fn create_session(
    State(engine): State<Arc<FileEngine>>,
    Json(body): Json<CreateSession>,
) -> (StatusCode, Json<Value>) {
    state_result(engine.create_session(body).await)
}

async fn current_session(State(engine): State<Arc<FileEngine>>) -> (StatusCode, Json<Value>) {
    match engine.current_session().await {
        Ok(Some(state)) => state_result(Ok(state)),
        Ok(None) => ok_json(json!({ "session": null })),
        Err(err) => err_tuple(&err),
    }
}

async fn get_session(
    State(engine): State<Arc<FileEngine>>,
    Path(id): Path<String>,
) -> (StatusCode, Json<Value>) {
    state_result(engine.session(&id).await)
}

async fn preserve(
    State(engine): State<Arc<FileEngine>>,
    Path(id): Path<String>,
) -> (StatusCode, Json<Value>) {
    state_result(engine.preserve(&id).await)
}

async fn resume(
    State(engine): State<Arc<FileEngine>>,
    Path(id): Path<String>,
) -> (StatusCode, Json<Value>) {
    state_result(engine.resume(&id).await)
}

async fn end_session(
    State(engine): State<Arc<FileEngine>>,
    Path(id): Path<String>,
) -> (StatusCode, Json<Value>) {
    state_result(engine.end_session(&id).await)
}

#[derive(Deserialize)]
struct TeachBody {
    step: u8,
}

async fn teach_step(
    State(engine): State<Arc<FileEngine>>,
    Path(id): Path<String>,
    Json(body): Json<TeachBody>,
) -> (StatusCode, Json<Value>) {
    match engine.teach_step(&id, body.step).await {
        Ok(value) => ok_json(value),
        Err(err) => err_tuple(&err),
    }
}

#[derive(Deserialize)]
struct PartnerQuery {
    #[serde(rename = "fileId")]
    file_id: String,
}

async fn partners(
    State(engine): State<Arc<FileEngine>>,
    Query(query): Query<PartnerQuery>,
) -> (StatusCode, Json<Value>) {
    match engine.partners(&query.file_id).await {
        Ok(partners) => ok_json(json!({ "partners": partners })),
        Err(err) => err_tuple(&err),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RecipeBody {
    #[serde(default)]
    session_id: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    actions: Value,
}

async fn save_recipe(
    State(engine): State<Arc<FileEngine>>,
    Json(body): Json<RecipeBody>,
) -> (StatusCode, Json<Value>) {
    match engine
        .save_recipe(body.session_id, body.name, body.actions)
        .await
    {
        Ok(value) => ok_json(value),
        Err(err) => err_tuple(&err),
    }
}

async fn list_recipes(State(engine): State<Arc<FileEngine>>) -> (StatusCode, Json<Value>) {
    match engine.list_recipes().await {
        Ok(recipes) => ok_json(json!({ "recipes": recipes })),
        Err(err) => err_tuple(&err),
    }
}

async fn replay_recipe(
    State(engine): State<Arc<FileEngine>>,
    Path(id): Path<String>,
) -> (StatusCode, Json<Value>) {
    state_result(engine.replay_recipe(&id).await)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RecordingBody {
    session_id: String,
    action: String,
}

async fn recordings(
    State(engine): State<Arc<FileEngine>>,
    Json(body): Json<RecordingBody>,
) -> (StatusCode, Json<Value>) {
    match engine.recording(&body.action, &body.session_id).await {
        Ok(value) => ok_json(value),
        Err(err) => err_tuple(&err),
    }
}

async fn progress(State(engine): State<Arc<FileEngine>>) -> (StatusCode, Json<Value>) {
    ok_json(serde_json::to_value(engine.progress().await).unwrap_or(json!({})))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LoadBody {
    #[serde(default)]
    file_id: Option<String>,
    #[serde(default)]
    asset_id: Option<String>,
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    stream_id: Option<String>,
    #[serde(default)]
    stream_url: Option<String>,
    #[serde(default)]
    official_id: Option<String>,
    #[serde(default)]
    overwrite: bool,
}

async fn load_deck(
    State(engine): State<Arc<FileEngine>>,
    Path(deck): Path<String>,
    Json(body): Json<LoadBody>,
) -> (StatusCode, Json<Value>) {
    let Some(deck) = parse_deck(&deck) else {
        return err_tuple(&EngineError::conflict("盘位是 A 或 B。"));
    };
    if body.url.is_some()
        || body.stream_id.is_some()
        || body.stream_url.is_some()
        || body.official_id.is_some()
    {
        return err_tuple(&EngineError::stream_rejected());
    }
    let Some(file_id) = body.file_id.or(body.asset_id) else {
        return err_tuple(&EngineError::conflict("上盘需要 fileId。"));
    };
    state_result(engine.load_deck(deck, &file_id, body.overwrite).await)
}

async fn eject_deck(
    State(engine): State<Arc<FileEngine>>,
    Path(deck): Path<String>,
) -> (StatusCode, Json<Value>) {
    let Some(deck) = parse_deck(&deck) else {
        return err_tuple(&EngineError::conflict("盘位是 A 或 B。"));
    };
    state_result(engine.eject_deck(deck).await)
}

async fn control(
    State(engine): State<Arc<FileEngine>>,
    Json(op): Json<ControlOp>,
) -> (StatusCode, Json<Value>) {
    state_result(engine.control(op).await)
}

async fn analysis(
    State(engine): State<Arc<FileEngine>>,
    Path(file_id): Path<String>,
) -> (StatusCode, Json<Value>) {
    match engine.analysis(&file_id).await {
        Ok(value) => ok_json(value),
        Err(err) => err_tuple(&err),
    }
}

async fn stems(
    State(engine): State<Arc<FileEngine>>,
    Path(file_id): Path<String>,
) -> (StatusCode, Json<Value>) {
    match engine.request_stems(&file_id).await {
        Ok(value) => ok_json(value),
        Err(err) => err_tuple(&err),
    }
}

fn parse_deck(value: &str) -> Option<DeckId> {
    match value {
        "A" | "a" => Some(DeckId::A),
        "B" | "b" => Some(DeckId::B),
        _ => None,
    }
}

fn state_result(
    result: Result<crate::engine::EngineState, EngineError>,
) -> (StatusCode, Json<Value>) {
    match result {
        Ok(state) => match serde_json::to_value(state) {
            Ok(value) => ok_json(value),
            Err(err) => err_tuple(&EngineError::storage(err.to_string())),
        },
        Err(err) => err_tuple(&err),
    }
}

#[allow(dead_code)]
pub async fn register_asset(engine: &FileEngine, asset: AssetRecord) -> Result<(), EngineError> {
    engine.register_asset(asset).await
}
