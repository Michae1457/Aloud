//! Hand-off state machine for switching between playback layers.
//!
//! HARD CONSTRAINTS:
//! - Two layers must NEVER stack on the same output
//! - Hand-off always uses explicit state machine transitions
//! - Streaming NEVER enters the file engine

use crate::layer::LayerManager;
use crate::scrobble::ScrobbleClient;
use aloud_types::{
    HandoffResponse, HandoffState, HandoffToFileRequest, HandoffToOfficialRequest, PlaybackError,
    PlaybackLayer,
};
use std::sync::Arc;
use tokio::sync::{broadcast, RwLock};
use tracing::{debug, error, info, warn};
use uuid::Uuid;

/// Hand-off progress event.
#[derive(Debug, Clone)]
pub struct HandoffEvent {
    pub state: HandoffState,
    pub from_layer: PlaybackLayer,
    pub to_layer: PlaybackLayer,
    pub message: Option<String>,
    pub error: Option<String>,
}

/// Hand-off context (internal state during transition).
#[derive(Debug, Clone)]
struct HandoffContext {
    id: Uuid,
    from_layer: PlaybackLayer,
    to_layer: PlaybackLayer,
    state: HandoffState,
    source_position_ms: u64,
    target_asset_id: Option<Uuid>,
    target_track_id: Option<String>,
    error: Option<String>,
}

/// Hand-off manager - orchestrates layer transitions.
pub struct HandoffManager {
    layer: Arc<LayerManager>,
    scrobble: Arc<ScrobbleClient>,
    current: RwLock<Option<HandoffContext>>,
    event_tx: broadcast::Sender<HandoffEvent>,
}

impl HandoffManager {
    /// Create a new hand-off manager.
    pub fn new(layer: Arc<LayerManager>, scrobble: Arc<ScrobbleClient>) -> Self {
        let (event_tx, _) = broadcast::channel(100);

        Self {
            layer,
            scrobble,
            current: RwLock::new(None),
            event_tx,
        }
    }

    /// Subscribe to hand-off events.
    pub fn subscribe(&self) -> broadcast::Receiver<HandoffEvent> {
        self.event_tx.subscribe()
    }

    /// Check if hand-off is in progress.
    pub async fn is_in_progress(&self) -> bool {
        self.current.read().await.is_some()
    }

    /// Get current hand-off state.
    pub async fn get_state(&self) -> HandoffState {
        self.current
            .read()
            .await
            .as_ref()
            .map(|c| c.state)
            .unwrap_or(HandoffState::Idle)
    }

    /// Initiate hand-off from official to file layer.
    ///
    /// This transfers playback from streaming to a local file.
    /// CONSTRAINT: Streaming must be stopped before file engine starts.
    pub async fn handoff_to_file(
        &self,
        request: HandoffToFileRequest,
    ) -> Result<HandoffResponse, PlaybackError> {
        if self.is_in_progress().await {
            return Err(PlaybackError::HandoffInProgress);
        }

        if !self.layer.is_layer_available(PlaybackLayer::File) {
            return Err(PlaybackError::HandoffTargetNotReady(
                "File engine not available".to_string(),
            ));
        }

        let from_layer = self.layer.active_layer().await;

        if from_layer == PlaybackLayer::File {
            return Ok(HandoffResponse {
                success: true,
                state: HandoffState::Idle,
                from_layer,
                to_layer: PlaybackLayer::File,
                error: None,
            });
        }

        let ctx = HandoffContext {
            id: Uuid::new_v4(),
            from_layer,
            to_layer: PlaybackLayer::File,
            state: HandoffState::Preparing,
            source_position_ms: request.resume_position_ms,
            target_asset_id: Some(request.asset_id),
            target_track_id: None,
            error: None,
        };

        *self.current.write().await = Some(ctx.clone());
        self.broadcast_event(&ctx, None).await;

        match self.execute_handoff(ctx).await {
            Ok(ctx) => {
                let response = HandoffResponse {
                    success: true,
                    state: ctx.state,
                    from_layer: ctx.from_layer,
                    to_layer: ctx.to_layer,
                    error: None,
                };
                *self.current.write().await = None;
                Ok(response)
            }
            Err((_ctx, e)) => {
                *self.current.write().await = None;
                // Return Err so HTTP handlers can emit non-2xx. Do not wrap
                // failures as Ok(success:false) — peers treated that as success.
                Err(e)
            }
        }
    }

    /// Initiate hand-off from file to official layer.
    ///
    /// This transfers playback from local file to streaming.
    /// CONSTRAINT: File playback must be stopped before streaming starts.
    pub async fn handoff_to_official(
        &self,
        request: HandoffToOfficialRequest,
    ) -> Result<HandoffResponse, PlaybackError> {
        if self.is_in_progress().await {
            return Err(PlaybackError::HandoffInProgress);
        }

        if !self.layer.is_layer_available(PlaybackLayer::Official) {
            return Err(PlaybackError::HandoffTargetNotReady(
                "Official service not available".to_string(),
            ));
        }

        let from_layer = self.layer.active_layer().await;

        if from_layer == PlaybackLayer::Official {
            return Ok(HandoffResponse {
                success: true,
                state: HandoffState::Idle,
                from_layer,
                to_layer: PlaybackLayer::Official,
                error: None,
            });
        }

        let ctx = HandoffContext {
            id: Uuid::new_v4(),
            from_layer,
            to_layer: PlaybackLayer::Official,
            state: HandoffState::Preparing,
            source_position_ms: request.resume_position_ms,
            target_asset_id: None,
            target_track_id: Some(request.track_id),
            error: None,
        };

        *self.current.write().await = Some(ctx.clone());
        self.broadcast_event(&ctx, None).await;

        match self.execute_handoff(ctx).await {
            Ok(ctx) => {
                let response = HandoffResponse {
                    success: true,
                    state: ctx.state,
                    from_layer: ctx.from_layer,
                    to_layer: ctx.to_layer,
                    error: None,
                };
                *self.current.write().await = None;
                Ok(response)
            }
            Err((_ctx, e)) => {
                *self.current.write().await = None;
                Err(e)
            }
        }
    }

    /// Cancel ongoing hand-off.
    pub async fn cancel(&self) -> Result<(), PlaybackError> {
        let mut current = self.current.write().await;

        if let Some(mut ctx) = current.take() {
            ctx.state = HandoffState::Failed;
            ctx.error = Some("Cancelled".to_string());
            self.broadcast_event(&ctx, Some("Hand-off cancelled")).await;
            self.layer.force_deactivate().await;
        }

        Ok(())
    }

    /// Execute the hand-off state machine.
    async fn execute_handoff(
        &self,
        mut ctx: HandoffContext,
    ) -> Result<HandoffContext, (HandoffContext, PlaybackError)> {
        ctx.state = HandoffState::StoppingSource;
        self.update_context(&ctx).await;
        self.broadcast_event(&ctx, Some("Stopping source layer")).await;

        if ctx.from_layer != PlaybackLayer::None {
            if let Err(e) = self.layer.deactivate().await {
                ctx.state = HandoffState::Failed;
                ctx.error = Some(e.to_string());
                self.broadcast_event(&ctx, None).await;
                return Err((ctx, e));
            }
        }

        tokio::time::sleep(tokio::time::Duration::from_millis(50)).await;

        ctx.state = HandoffState::StartingTarget;
        self.update_context(&ctx).await;
        self.broadcast_event(&ctx, Some("Starting target layer")).await;

        if let Err(e) = self.layer.activate(ctx.to_layer).await {
            ctx.state = HandoffState::Failed;
            ctx.error = Some(e.to_string());
            self.broadcast_event(&ctx, None).await;
            return Err((ctx, e));
        }

        ctx.state = HandoffState::Complete;
        self.update_context(&ctx).await;
        self.broadcast_event(&ctx, Some("Hand-off complete")).await;

        info!(
            "Hand-off complete: {:?} -> {:?}",
            ctx.from_layer, ctx.to_layer
        );

        Ok(ctx)
    }

    async fn update_context(&self, ctx: &HandoffContext) {
        if let Some(current) = self.current.write().await.as_mut() {
            current.state = ctx.state;
            current.error = ctx.error.clone();
        }
    }

    async fn broadcast_event(&self, ctx: &HandoffContext, message: Option<&str>) {
        let event = HandoffEvent {
            state: ctx.state,
            from_layer: ctx.from_layer,
            to_layer: ctx.to_layer,
            message: message.map(String::from),
            error: ctx.error.clone(),
        };
        let _ = self.event_tx.send(event);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn setup() -> (Arc<LayerManager>, Arc<ScrobbleClient>, HandoffManager) {
        let layer = Arc::new(LayerManager::new());
        let scrobble = Arc::new(ScrobbleClient::new("http://localhost:9999".to_string()));
        let manager = HandoffManager::new(layer.clone(), scrobble.clone());
        (layer, scrobble, manager)
    }

    #[tokio::test]
    async fn test_initial_state() {
        let (_, _, manager) = setup();
        assert!(!manager.is_in_progress().await);
        assert_eq!(manager.get_state().await, HandoffState::Idle);
    }

    #[tokio::test]
    async fn test_handoff_to_file_unavailable() {
        let (_, _, manager) = setup();

        let request = HandoffToFileRequest {
            asset_id: Uuid::new_v4(),
            resume_position_ms: 0,
        };

        let result = manager.handoff_to_file(request).await;
        assert!(matches!(result, Err(PlaybackError::HandoffTargetNotReady(_))));
    }

    #[tokio::test]
    async fn test_handoff_to_file_success() {
        let (layer, _, manager) = setup();
        layer.set_file_available(true).await;

        let request = HandoffToFileRequest {
            asset_id: Uuid::new_v4(),
            resume_position_ms: 5000,
        };

        let response = manager.handoff_to_file(request).await.unwrap();
        assert!(response.success);
        assert_eq!(response.state, HandoffState::Complete);
        assert_eq!(response.to_layer, PlaybackLayer::File);
    }

    #[tokio::test]
    async fn test_handoff_to_official_success() {
        let (layer, _, manager) = setup();
        layer.set_official_available(true).await;

        let request = HandoffToOfficialRequest {
            track_id: "test_track".to_string(),
            resume_position_ms: 10000,
        };

        let response = manager.handoff_to_official(request).await.unwrap();
        assert!(response.success);
        assert_eq!(response.state, HandoffState::Complete);
        assert_eq!(response.to_layer, PlaybackLayer::Official);
    }

    #[tokio::test]
    async fn test_handoff_to_official_unavailable_is_err() {
        let (_, _, manager) = setup();
        // Official layer not marked available → Err (not Ok(success:false)).
        let request = HandoffToOfficialRequest {
            track_id: "test_track".to_string(),
            resume_position_ms: 0,
        };
        let result = manager.handoff_to_official(request).await;
        assert!(matches!(
            result,
            Err(PlaybackError::HandoffTargetNotReady(_))
        ));
    }

    #[tokio::test]
    async fn test_handoff_already_on_target() {
        let (layer, _, manager) = setup();
        layer.set_file_available(true).await;
        layer.activate(PlaybackLayer::File).await.unwrap();

        let request = HandoffToFileRequest {
            asset_id: Uuid::new_v4(),
            resume_position_ms: 0,
        };

        let response = manager.handoff_to_file(request).await.unwrap();
        assert!(response.success);
        assert_eq!(response.state, HandoffState::Idle);
    }
}
