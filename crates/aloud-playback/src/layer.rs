//! Playback layer management.
//!
//! Ensures exclusive access - only one layer active at a time.
//! HARD CONSTRAINT: Two layers must NEVER stack on the same output.

use aloud_types::{PlaybackError, PlaybackLayer, PlaybackLayerState};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use tokio::sync::{broadcast, RwLock};
use tracing::{debug, error, info, warn};

/// Playback layer manager.
///
/// Enforces the invariant that only one playback layer can be active at a time.
pub struct LayerManager {
    state: RwLock<PlaybackLayerState>,
    official_available: AtomicBool,
    file_available: AtomicBool,
    event_tx: broadcast::Sender<PlaybackLayerState>,
}

impl LayerManager {
    /// Create a new layer manager.
    pub fn new() -> Self {
        let (event_tx, _) = broadcast::channel(100);

        Self {
            state: RwLock::new(PlaybackLayerState::default()),
            official_available: AtomicBool::new(false),
            file_available: AtomicBool::new(false),
            event_tx,
        }
    }

    /// Subscribe to layer state changes.
    pub fn subscribe(&self) -> broadcast::Receiver<PlaybackLayerState> {
        self.event_tx.subscribe()
    }

    /// Get current layer state.
    pub async fn get_state(&self) -> PlaybackLayerState {
        self.state.read().await.clone()
    }

    /// Get active layer.
    pub async fn active_layer(&self) -> PlaybackLayer {
        self.state.read().await.active_layer
    }

    /// Check if a layer is available.
    pub fn is_layer_available(&self, layer: PlaybackLayer) -> bool {
        match layer {
            PlaybackLayer::None => true,
            PlaybackLayer::Official => self.official_available.load(Ordering::SeqCst),
            PlaybackLayer::File => self.file_available.load(Ordering::SeqCst),
        }
    }

    /// Set official layer availability.
    pub async fn set_official_available(&self, available: bool) {
        self.official_available.store(available, Ordering::SeqCst);
        self.state.write().await.official_available = available;
        self.broadcast_state().await;
        debug!("Official layer available: {}", available);
    }

    /// Set file layer availability.
    pub async fn set_file_available(&self, available: bool) {
        self.file_available.store(available, Ordering::SeqCst);
        self.state.write().await.file_available = available;
        self.broadcast_state().await;
        debug!("File layer available: {}", available);
    }

    /// Activate a layer (deactivates current layer first).
    ///
    /// Returns error if target layer is not available or if
    /// another layer is currently active.
    pub async fn activate(&self, layer: PlaybackLayer) -> Result<(), PlaybackError> {
        if !self.is_layer_available(layer) {
            return Err(match layer {
                PlaybackLayer::Official => PlaybackError::ServiceUnavailable(
                    "Official layer not available".to_string(),
                ),
                PlaybackLayer::File => PlaybackError::HandoffTargetNotReady(
                    "File engine not available".to_string(),
                ),
                PlaybackLayer::None => return Ok(()),
            });
        }

        let mut state = self.state.write().await;

        if state.active_layer != PlaybackLayer::None && state.active_layer != layer {
            return Err(PlaybackError::HandoffInProgress);
        }

        state.active_layer = layer;
        drop(state);

        self.broadcast_state().await;
        info!("Activated layer: {:?}", layer);

        Ok(())
    }

    /// Deactivate current layer.
    pub async fn deactivate(&self) -> Result<PlaybackLayer, PlaybackError> {
        let mut state = self.state.write().await;
        let previous = state.active_layer;
        state.active_layer = PlaybackLayer::None;
        drop(state);

        self.broadcast_state().await;
        info!("Deactivated layer: {:?}", previous);

        Ok(previous)
    }

    /// Force deactivate (for error recovery).
    pub async fn force_deactivate(&self) {
        let mut state = self.state.write().await;
        state.active_layer = PlaybackLayer::None;
        drop(state);
        self.broadcast_state().await;
        warn!("Force deactivated all layers");
    }

    async fn broadcast_state(&self) {
        let state = self.state.read().await.clone();
        let _ = self.event_tx.send(state);
    }
}

impl Default for LayerManager {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_initial_state() {
        let manager = LayerManager::new();
        let state = manager.get_state().await;

        assert_eq!(state.active_layer, PlaybackLayer::None);
        assert!(!state.official_available);
        assert!(!state.file_available);
    }

    #[tokio::test]
    async fn test_layer_availability() {
        let manager = LayerManager::new();

        assert!(!manager.is_layer_available(PlaybackLayer::Official));
        assert!(!manager.is_layer_available(PlaybackLayer::File));

        manager.set_official_available(true).await;
        assert!(manager.is_layer_available(PlaybackLayer::Official));

        manager.set_file_available(true).await;
        assert!(manager.is_layer_available(PlaybackLayer::File));
    }

    #[tokio::test]
    async fn test_activate_unavailable_layer() {
        let manager = LayerManager::new();

        let result = manager.activate(PlaybackLayer::Official).await;
        assert!(matches!(result, Err(PlaybackError::ServiceUnavailable(_))));
    }

    #[tokio::test]
    async fn test_activate_layer() {
        let manager = LayerManager::new();
        manager.set_official_available(true).await;

        manager.activate(PlaybackLayer::Official).await.unwrap();
        assert_eq!(manager.active_layer().await, PlaybackLayer::Official);

        let prev = manager.deactivate().await.unwrap();
        assert_eq!(prev, PlaybackLayer::Official);
        assert_eq!(manager.active_layer().await, PlaybackLayer::None);
    }

    #[tokio::test]
    async fn test_cannot_activate_while_another_active() {
        let manager = LayerManager::new();
        manager.set_official_available(true).await;
        manager.set_file_available(true).await;

        manager.activate(PlaybackLayer::Official).await.unwrap();

        let result = manager.activate(PlaybackLayer::File).await;
        assert!(matches!(result, Err(PlaybackError::HandoffInProgress)));
    }

    #[tokio::test]
    async fn test_force_deactivate() {
        let manager = LayerManager::new();
        manager.set_official_available(true).await;
        manager.activate(PlaybackLayer::Official).await.unwrap();

        manager.force_deactivate().await;
        assert_eq!(manager.active_layer().await, PlaybackLayer::None);
    }
}
