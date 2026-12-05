//! File dual-deck practice engine: sessions, exclusivity, and SQLite state.

use crate::audio::{
    analyze, beat_phase, camelot_compatible, choose_route, crossfade_gains, db_to_lin, decode_file,
    eq_gain, hash_file, is_stream_token, lin_to_db, phase_error, probe_ffmpeg, render_channel,
    route_block, snap_ms, write_wav_stereo, Analysis, BandSplit, DeviceProfile, Echo, Ola,
    OutputRoute, Pcm, Reverb, SplitCueParams, ToneFilter, BUFFER_MS, CUE_GAIN_DB,
    PARTNER_NEEDS_FILE, SAMPLE_RATE, SPLIT_NOTE,
};
use crate::db::Store;
use crate::error::EngineError;
use crate::output::{AudioPreference, OutputInfo, OutputSlot, Pull, BACKEND_NULL};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions};
use sqlx::Row;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::{broadcast, Mutex};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeckId {
    A,
    B,
}

impl Default for DeckId {
    fn default() -> Self {
        Self::A
    }
}

impl DeckId {
    pub fn index(self) -> usize {
        match self {
            Self::A => 0,
            Self::B => 1,
        }
    }

    pub fn other(self) -> Self {
        match self {
            Self::A => Self::B,
            Self::B => Self::A,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::A => "A",
            Self::B => "B",
        }
    }
}

#[derive(Debug, Clone)]
pub struct EngineOptions {
    pub nolan_base: Option<String>,
    pub core_base: Option<String>,
    /// Hayden's library sqlite (`aloud.db`). After Hours lists that catalog and
    /// sends the asset id as `fileId`. The path stays in this file, never in the UI.
    pub library_db: Option<PathBuf>,
    pub devices: DeviceProfile,
    pub clock: bool,
    /// `Auto` opens the default output device when the file layer is current.
    pub audio: AudioPreference,
}

impl Default for EngineOptions {
    fn default() -> Self {
        Self {
            nolan_base: None,
            core_base: None,
            library_db: None,
            devices: DeviceProfile::default(),
            clock: false,
            audio: AudioPreference::Auto,
        }
    }
}

/// Same default as aloud-core `Config::default`: `data_local_dir/aloud/aloud.db`.
pub fn default_core_library_db() -> Option<PathBuf> {
    Some(dirs::data_local_dir()?.join("aloud").join("aloud.db"))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetRecord {
    pub file_id: String,
    pub path: Option<String>,
    pub title: String,
    pub artist: String,
    pub source_kind: String,
    pub is_placeholder: bool,
    pub engine_usable: bool,
    pub container: String,
    #[serde(default)]
    pub bpm: Option<f32>,
    #[serde(default)]
    pub musical_key: Option<String>,
    #[serde(default)]
    pub recording_id: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateSession {
    #[serde(default)]
    pub file_ids: Vec<String>,
    #[serde(default)]
    pub stream_only: bool,
    #[serde(default)]
    pub empty_library: bool,
    #[serde(default)]
    pub primary_deck: DeckId,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HandoffFile {
    #[serde(default)]
    pub file_id: Option<String>,
    #[serde(default)]
    pub asset_id: Option<String>,
    #[serde(default)]
    pub deck: Option<DeckId>,
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub resume_position_ms: Option<f64>,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub stream_id: Option<String>,
    #[serde(default)]
    pub stream_url: Option<String>,
    #[serde(default)]
    pub official_id: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HandoffOfficial {
    #[serde(default)]
    pub recording_id: Option<String>,
    #[serde(default)]
    pub encrypted_id: Option<String>,
    #[serde(default)]
    pub original_id: Option<String>,
    #[serde(default)]
    pub track_id: Option<String>,
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub preview: Option<bool>,
    #[serde(default)]
    pub resume_position_ms: Option<u64>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum ControlOp {
    Play {
        deck: DeckId,
    },
    Pause {
        deck: DeckId,
    },
    Cue {
        deck: DeckId,
    },
    Seek {
        deck: DeckId,
        position_ms: f64,
    },
    Speed {
        deck: DeckId,
        speed: f32,
    },
    Keylock {
        deck: DeckId,
        enabled: bool,
    },
    Jog {
        deck: DeckId,
        displacement_ms: f64,
        #[serde(default)]
        scratch: bool,
    },
    HotCue {
        deck: DeckId,
        index: u8,
        action: String,
    },
    Loop {
        deck: DeckId,
        action: String,
        #[serde(default)]
        beats: Option<u32>,
    },
    BeatJump {
        deck: DeckId,
        beats: i32,
    },
    Quantize {
        deck: DeckId,
        enabled: bool,
    },
    Sync {
        deck: DeckId,
        enabled: bool,
    },
    Gain {
        deck: DeckId,
        value: f32,
    },
    Eq {
        deck: DeckId,
        band: String,
        value: f32,
    },
    Filter {
        deck: DeckId,
        value: f32,
    },
    Fader {
        deck: DeckId,
        value: f32,
    },
    Crossfader {
        value: f32,
    },
    Effect {
        deck: DeckId,
        kind: String,
        enabled: bool,
        #[serde(default)]
        amount: Option<f32>,
    },
    Pfl {
        deck: DeckId,
        enabled: bool,
    },
    CueMix {
        value: f32,
    },
    Split {
        enabled: bool,
    },
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineState {
    pub started: bool,
    pub engine_running: bool,
    pub audio_device_open: bool,
    pub audio_backend: String,
    pub buffer_ms: u32,
    pub sample_rate: u32,
    pub decoder: String,
    pub ffmpeg: String,
    pub layer: String,
    pub file_sounding: bool,
    pub official_sounding: bool,
    pub file_accepts_transport: bool,
    pub official_accepts_transport: bool,
    pub official_recording_id: Option<String>,
    pub dual_deck: bool,
    pub mixer_active: bool,
    pub dual_waveform: bool,
    pub teach_enabled: bool,
    pub preserved: bool,
    pub session_id: Option<String>,
    pub workbench: String,
    pub teach_step: u8,
    pub steps_completed: u8,
    pub sync_hand_practiced: bool,
    pub route: String,
    pub split_enabled: bool,
    pub split_locked: bool,
    pub split_note: String,
    pub cue_mix: f32,
    pub cue_gain_db: f32,
    pub master_gain: f32,
    pub crossfader: f32,
    pub phase: PhaseView,
    pub levels: LevelView,
    pub decks: DeckPair,
    pub ready: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PhaseView {
    pub error_beats: f64,
    pub lead: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LevelView {
    pub master: f32,
    pub cue: f32,
    pub a: f32,
    pub b: f32,
}

#[derive(Debug, Clone, Serialize)]
pub struct DeckPair {
    #[serde(rename = "A")]
    pub a: DeckView,
    #[serde(rename = "B")]
    pub b: DeckView,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeckView {
    pub file_id: Option<String>,
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub position_ms: f64,
    pub duration_ms: f64,
    pub bpm: Option<f32>,
    pub key: Option<String>,
    pub key_name: Option<String>,
    pub speed: f32,
    pub keylock: bool,
    pub gain: f32,
    pub eq: EqView,
    pub filter: f32,
    pub fader: f32,
    pub pfl: bool,
    pub quantize: bool,
    pub sync: bool,
    pub main_cue_ms: Option<f64>,
    pub hot_cues: Vec<HotCueView>,
    pub loop_region: Option<LoopRegion>,
    pub analysis_status: String,
    pub waveform: WaveformView,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EqView {
    pub high: f32,
    pub mid: f32,
    pub low: f32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HotCueView {
    pub index: u8,
    pub position_ms: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LoopRegion {
    pub start_ms: f64,
    pub end_ms: f64,
    pub active: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WaveformView {
    pub peaks: Vec<f32>,
    pub beat_grid: Vec<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    #[serde(default)]
    pub last_session_id: Option<String>,
    #[serde(default)]
    pub sync_hand_practiced: bool,
    #[serde(default)]
    pub teach_steps_completed: u8,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Partner {
    pub file_id: String,
    pub title: String,
    pub artist: String,
    pub has_file: bool,
    pub can_load_to_deck: bool,
    pub reason: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blocked_label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub play_count: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_heard_at: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
struct DeckSnap {
    file_id: Option<String>,
    path: Option<String>,
    title: String,
    artist: String,
    content_hash: Option<String>,
    duration_ms: f64,
    position_ms: f64,
    transport_playing: bool,
    speed: f32,
    keylock: bool,
    gain: f32,
    eq_hi: f32,
    eq_mid: f32,
    eq_low: f32,
    filter: f32,
    fader: f32,
    pfl: bool,
    quantize: bool,
    sync: bool,
    main_cue_ms: Option<f64>,
    hot_cues: [Option<f64>; 8],
    loop_region: Option<LoopRegion>,
    effect_kind: String,
    effect_enabled: bool,
    effect_amount: f32,
    bpm: Option<f32>,
    musical_key: Option<String>,
    key_name: Option<String>,
    analysis_status: String,
    play_session_id: Option<String>,
    play_started_at: Option<String>,
    heard_ms: i64,
}

impl Default for DeckSnap {
    fn default() -> Self {
        Self {
            file_id: None,
            path: None,
            title: String::new(),
            artist: String::new(),
            content_hash: None,
            duration_ms: 0.0,
            position_ms: 0.0,
            transport_playing: false,
            speed: 1.0,
            keylock: true,
            gain: 1.0,
            eq_hi: 0.5,
            eq_mid: 0.5,
            eq_low: 0.5,
            filter: 0.5,
            fader: 1.0,
            pfl: false,
            quantize: true,
            sync: false,
            main_cue_ms: None,
            hot_cues: [None; 8],
            loop_region: None,
            effect_kind: "none".into(),
            effect_enabled: false,
            effect_amount: 0.4,
            bpm: None,
            musical_key: None,
            key_name: None,
            analysis_status: "empty".into(),
            play_session_id: None,
            play_started_at: None,
            heard_ms: 0,
        }
    }
}

struct LiveDeck {
    snap: DeckSnap,
    pcm: Option<Arc<Pcm>>,
    analysis: Option<Analysis>,
    pos: f64,
    ola_l: Ola,
    ola_r: Ola,
    band_l: BandSplit,
    band_r: BandSplit,
    filter_l: ToneFilter,
    filter_r: ToneFilter,
    echo_l: Echo,
    echo_r: Echo,
    reverb_l: Reverb,
    reverb_r: Reverb,
    scratch_left: f64,
}

impl LiveDeck {
    fn empty() -> Self {
        Self::from_snap(DeckSnap::default(), None, None)
    }

    fn from_snap(snap: DeckSnap, pcm: Option<Arc<Pcm>>, analysis: Option<Analysis>) -> Self {
        let pos = ms_to_samples(snap.position_ms);
        let mut deck = Self {
            snap,
            pcm,
            analysis,
            pos,
            ola_l: Ola::default(),
            ola_r: Ola::default(),
            band_l: BandSplit::default(),
            band_r: BandSplit::default(),
            filter_l: ToneFilter::default(),
            filter_r: ToneFilter::default(),
            echo_l: Echo::default(),
            echo_r: Echo::default(),
            reverb_l: Reverb::default(),
            reverb_r: Reverb::default(),
            scratch_left: 0.0,
        };
        deck.ola_l.reset(pos);
        deck.ola_r.reset(pos);
        deck
    }

    fn sync_pos(&mut self) {
        self.snap.position_ms = samples_to_ms(self.pos);
    }
}

struct LiveSession {
    id: String,
    status: String,
    preserved: bool,
    workbench: String,
    primary: DeckId,
    teach_step: u8,
    steps_completed: u8,
    sync_hand_practiced: bool,
    cue_mix: f32,
    master_gain: f32,
    cue_gain: f32,
    crossfader: f32,
    decks: [LiveDeck; 2],
    created_at: i64,
    updated_at: i64,
}

struct Gate {
    layer: String,
    file_sounding: bool,
    official_sounding: bool,
    file_transport: bool,
    official_transport: bool,
    official_recording_id: Option<String>,
    audio_open: bool,
    ready: bool,
}

impl Gate {
    fn idle() -> Self {
        Self {
            layer: "idle".into(),
            file_sounding: false,
            official_sounding: false,
            file_transport: false,
            official_transport: false,
            official_recording_id: None,
            audio_open: false,
            ready: false,
        }
    }

    fn exclusive(&self) -> bool {
        !(self.file_sounding && self.official_sounding)
            && !(self.file_transport && self.official_transport)
    }
}

struct ActiveRecording {
    id: String,
    session_id: String,
    samples: Vec<f32>,
    started_at: i64,
}

struct Live {
    gate: Gate,
    session: Option<LiveSession>,
    assets: HashMap<String, AssetRecord>,
    devices: DeviceProfile,
    split_request: Option<bool>,
    recording: Option<ActiveRecording>,
    levels: LevelView,
    ffmpeg: String,
    progress: Progress,
    /// Real backend name. `"null"` until a device or the capture clock is open.
    audio_backend: String,
    device_open: bool,
    /// The output callback is the transport clock, so the 20 ms tick must not render.
    output_drives_clock: bool,
    /// Route width we last tried to open (2 split, 4 phones).
    output_channels: u16,
    output_attempted: bool,
}

struct Prepared {
    asset: AssetRecord,
    pcm: Arc<Pcm>,
    analysis: Analysis,
    from_cache: bool,
}

pub struct FileEngine {
    store: Store,
    live: Arc<Mutex<Live>>,
    /// Send handle for the output. The cpal `Stream` stays on `aloud-file-output`.
    output: StdMutex<OutputSlot>,
    /// Serializes device open/close so two callers cannot start two streams.
    align_mu: Mutex<()>,
    events: broadcast::Sender<String>,
    opts: EngineOptions,
    db_path: PathBuf,
}

/// `Router::with_state` requires `Clone + Send + Sync + 'static`. This fails
/// the macOS release build if a `cpal::Stream` is stored on the engine again.
#[allow(dead_code)]
fn assert_file_engine_send_sync() {
    fn assert<T: Clone + Send + Sync + 'static>() {}
    assert::<Arc<FileEngine>>();
}

#[cfg(test)]
mod send_sync_tests {
    use super::*;

    #[test]
    fn file_engine_is_send_and_sync() {
        assert_file_engine_send_sync();
    }

    #[test]
    fn default_library_db_matches_core_data_dir() {
        let Some(path) = default_core_library_db() else {
            return;
        };
        let text = path.display().to_string();
        assert!(
            text.ends_with("aloud.db"),
            "core stores the library at data_local_dir/aloud/aloud.db, got {text}"
        );
        assert!(
            text.contains(&format!("aloud{}", std::path::MAIN_SEPARATOR)),
            "{text}"
        );
    }
}

impl FileEngine {
    pub async fn open(path: &Path, opts: EngineOptions) -> Result<Arc<Self>, EngineError> {
        let store = Store::open(path).await?;
        let assets = load_assets(&store).await?;
        let progress = match store.load_progress().await? {
            Some(body) => serde_json::from_str(&body).unwrap_or_default(),
            None => Progress::default(),
        };
        let mut session = None;
        if let Some(body) = store.latest_open_session().await? {
            if let Ok(raw) = serde_json::from_str::<PersistedSession>(&body) {
                session = Some(rehydrate(&store, raw).await?);
            }
        }
        let (events, _) = broadcast::channel(64);
        let live = Live {
            gate: Gate::idle(),
            session,
            assets,
            devices: opts.devices,
            split_request: None,
            recording: None,
            levels: LevelView {
                master: 0.0,
                cue: 0.0,
                a: 0.0,
                b: 0.0,
            },
            ffmpeg: probe_ffmpeg(),
            progress,
            audio_backend: BACKEND_NULL.into(),
            device_open: false,
            output_drives_clock: false,
            output_channels: 0,
            output_attempted: false,
        };
        Ok(Arc::new(Self {
            store,
            live: Arc::new(Mutex::new(live)),
            output: StdMutex::new(OutputSlot::closed()),
            align_mu: Mutex::new(()),
            events,
            opts,
            db_path: path.to_path_buf(),
        }))
    }

    pub async fn shutdown(&self) {
        self.stop_output();
        self.store.close().await;
    }

    pub fn subscribe(&self) -> broadcast::Receiver<String> {
        self.events.subscribe()
    }

    pub fn db_path(&self) -> &Path {
        &self.db_path
    }

    pub async fn register_asset(&self, asset: AssetRecord) -> Result<(), EngineError> {
        let body =
            serde_json::to_string(&asset).map_err(|err| EngineError::storage(err.to_string()))?;
        self.store
            .put_asset(&asset.file_id, &body, now_ms())
            .await?;
        self.live
            .lock()
            .await
            .assets
            .insert(asset.file_id.clone(), asset);
        Ok(())
    }

    pub async fn state(&self) -> EngineState {
        let live = self.live.lock().await;
        view(&live)
    }

    pub async fn exclusivity_ok(&self) -> bool {
        self.live.lock().await.gate.exclusive()
    }

    pub async fn create_session(&self, req: CreateSession) -> Result<EngineState, EngineError> {
        if req.stream_only || req.empty_library || req.file_ids.is_empty() {
            let mut live = self.live.lock().await;
            if live.gate.layer == "idle" {
                live.gate.audio_open = false;
                live.gate.file_sounding = false;
                live.gate.file_transport = false;
            }
            let mut state = view(&live);
            state.started = false;
            state.engine_running = false;
            if req.stream_only {
                state.workbench = "stream_only".into();
            } else if req.empty_library || req.file_ids.is_empty() {
                state.workbench = "empty".into();
            }
            if live.session.is_none() {
                state.audio_device_open = false;
            }
            return Ok(state);
        }
        for file_id in &req.file_ids {
            reject_stream_token(file_id)?;
        }
        if req.file_ids.len() > 2 {
            return Err(EngineError::conflict("第一版只做两路文件。"));
        }
        let mut prepared = Vec::new();
        for file_id in &req.file_ids {
            prepared.push(self.prepare_file(file_id).await?);
        }
        let mut scrobbles = Vec::new();
        {
            let mut live = self.live.lock().await;
            if let Some(prev) = live.session.as_mut() {
                if prev.status != "ended" {
                    scrobbles.extend(end_plays(prev));
                    prev.status = "ended".into();
                    prev.preserved = false;
                    save_session(&self.store, prev).await?;
                }
            }
            let primary = req.primary_deck;
            let mut session = new_session(primary);
            install_prepared(&mut session.decks[primary.index()], prepared.remove(0));
            if let Some(second) = prepared.pop() {
                install_prepared(&mut session.decks[primary.other().index()], second);
                session.workbench = "dual".into();
            } else {
                session.workbench = "single".into();
            }
            take_file_layer(&mut live.gate);
            live.session = Some(session);
            refresh_sound(&mut live);
            save_session(&self.store, live.session.as_ref().unwrap()).await?;
            self.publish("engineSwitching", json!({ "to": "file" }));
            self.publish(
                "engine.ready",
                json!({
                    "sessionId": live.session.as_ref().map(|s| s.id.clone()),
                    "route": route_of(&live).0.as_str(),
                }),
            );
            if let Some(session) = live.session.as_ref() {
                for deck in &session.decks {
                    if let Some(analysis) = &deck.analysis {
                        self.publish("engine.waveform", waveform_event(&deck.snap, analysis));
                    }
                }
            }
        }
        self.align_output().await;
        let state = self.state().await;
        self.dispatch_scrobbles(scrobbles).await;
        Ok(state)
    }

    pub async fn session(&self, id: &str) -> Result<EngineState, EngineError> {
        let live = self.live.lock().await;
        match &live.session {
            Some(session) if session.id == id => Ok(view(&live)),
            _ => {
                let body = self.store.session_by_id(id).await?;
                match body {
                    Some(_) => Err(EngineError::conflict(
                        "这场练习已经结束，当前内存里没有它。",
                    )),
                    None => Err(EngineError::conflict("没有这场练习。")),
                }
            }
        }
    }

    pub async fn current_session(&self) -> Result<Option<EngineState>, EngineError> {
        let live = self.live.lock().await;
        Ok(live.session.as_ref().map(|_| view(&live)))
    }

    pub async fn preserve(&self, id: &str) -> Result<EngineState, EngineError> {
        let mut scrobbles = Vec::new();
        {
            let mut live = self.live.lock().await;
            let session = current_mut(&mut live, id)?;
            for deck in &mut session.decks {
                deck.sync_pos();
                if deck.snap.transport_playing {
                    scrobbles.push(scrobble_json(deck, Some(now_iso())));
                }
            }
            session.preserved = true;
            session.status = "preserved".into();
            for deck in &mut session.decks {
                deck.sync_pos();
            }
            self.finish_recording(&mut live).await?;
            live.gate.layer = "idle".into();
            live.gate.file_sounding = false;
            live.gate.file_transport = false;
            live.gate.official_sounding = false;
            live.gate.official_transport = false;
            live.gate.audio_open = false;
            live.gate.ready = false;
            debug_assert!(live.gate.exclusive());
            save_session(&self.store, live.session.as_ref().unwrap()).await?;
        }
        self.align_output().await;
        let state = self.state().await;
        self.dispatch_scrobbles(scrobbles).await;
        Ok(state)
    }

    pub async fn resume(&self, id: &str) -> Result<EngineState, EngineError> {
        let mut live = self.live.lock().await;
        {
            let session = current_mut(&mut live, id)?;
            if session.status == "ended" {
                return Err(EngineError::conflict("这场练习已经结束。"));
            }
            for deck in &session.decks {
                if deck.snap.file_id.is_some() && deck.pcm.is_none() {
                    return Err(EngineError::file_missing(
                        "文件缺失或仍是云盘占位，等它下到这台电脑再练。",
                    ));
                }
            }
            session.preserved = false;
            session.status = "active".into();
        }
        live.gate.official_sounding = false;
        live.gate.official_transport = false;
        live.gate.official_recording_id = None;
        live.gate.layer = "file".into();
        live.gate.file_transport = true;
        live.gate.audio_open = true;
        live.gate.ready = true;
        refresh_sound(&mut live);
        debug_assert!(live.gate.exclusive());
        save_session(&self.store, live.session.as_ref().unwrap()).await?;
        self.publish("engine.ready", json!({ "sessionId": id, "restored": true }));
        drop(live);
        self.align_output().await;
        Ok(self.state().await)
    }

    pub async fn end_session(&self, id: &str) -> Result<EngineState, EngineError> {
        let mut scrobbles = Vec::new();
        {
            let mut live = self.live.lock().await;
            let session = current_mut(&mut live, id)?;
            scrobbles.extend(end_plays(session));
            session.status = "ended".into();
            session.preserved = false;
            self.finish_recording(&mut live).await?;
            save_session(&self.store, live.session.as_ref().unwrap()).await?;
            live.session = None;
            live.gate = Gate::idle();
        }
        self.align_output().await;
        let state = self.state().await;
        self.dispatch_scrobbles(scrobbles).await;
        Ok(state)
    }

    pub async fn teach_step(&self, id: &str, step: u8) -> Result<Value, EngineError> {
        if !(1..=4).contains(&step) {
            return Err(EngineError::conflict("教学步骤是 1 到 4。"));
        }
        let mut live = self.live.lock().await;
        let dual = live
            .session
            .as_ref()
            .map(|s| s.workbench == "dual")
            .unwrap_or(false);
        if !dual {
            return Err(EngineError::conflict("只有一路文件，先补上另一路再对拍。"));
        }
        let (sections, phase, practiced, steps, session_id) = {
            let session = current_mut(&mut live, id)?;
            session.teach_step = step;
            session.steps_completed |= 1 << (step - 1);
            if step == 2 && !session.decks.iter().any(|deck| deck.snap.sync) {
                session.sync_hand_practiced = true;
            }
            let sections = session.decks[0]
                .analysis
                .as_ref()
                .map(|analysis| analysis.sections.clone())
                .unwrap_or_default();
            let phase = phase_of(session);
            (
                sections,
                phase,
                session.sync_hand_practiced,
                session.steps_completed,
                session.id.clone(),
            )
        };
        if step == 2 && practiced {
            live.progress.sync_hand_practiced = true;
        }
        live.progress.teach_steps_completed |= steps;
        live.progress.last_session_id = Some(session_id);
        let body = json!({
            "step": step,
            "sections": sections,
            "phase": phase,
            "syncHandPracticed": practiced,
            "stepsCompleted": steps,
            "hint": if step == 2 && !practiced {
                "关掉 Sync，只用轻推把 B 盘对准 A 盘。"
            } else {
                ""
            }
        });
        let progress = serde_json::to_string(&live.progress).unwrap_or_else(|_| "{}".into());
        self.store.save_progress(&progress).await?;
        save_session(&self.store, live.session.as_ref().unwrap()).await?;
        Ok(body)
    }

    pub async fn handoff_to_file(&self, req: HandoffFile) -> Result<EngineState, EngineError> {
        if req.url.is_some()
            || req.stream_id.is_some()
            || req.stream_url.is_some()
            || req.official_id.is_some()
        {
            return Err(EngineError::stream_rejected());
        }
        let file_id = req
            .file_id
            .clone()
            .or(req.asset_id.clone())
            .ok_or_else(|| EngineError::conflict("上盘需要 fileId。"))?;
        reject_stream_token(&file_id)?;
        let prepared = self.prepare_file(&file_id).await?;
        if let Some(base) = &self.opts.core_base {
            let body = json!({
                "fileId": file_id,
                "assetId": uuid_or_null(&file_id),
                "deck": req.deck.unwrap_or(DeckId::A).as_str(),
                "sessionId": req.session_id,
                "resumePositionMs": req.resume_position_ms.unwrap_or(0.0) as u64,
            });
            notify_core_file_layer(base, &body).await?;
        }
        let deck = req.deck.unwrap_or(DeckId::A);
        let mut live = self.live.lock().await;
        self.publish("engineSwitching", json!({ "to": "file" }));
        if let Some(wanted) = &req.session_id {
            if let Some(session) = live.session.as_ref() {
                if &session.id != wanted {
                    return Err(EngineError::handoff_failed("sessionId 和当前练习不一致。"));
                }
            }
        }
        if live.session.is_none() {
            live.session = Some(new_session(deck));
        }
        let session = live.session.as_mut().unwrap();
        install_prepared(&mut session.decks[deck.index()], prepared);
        if let Some(ms) = req.resume_position_ms {
            let deck = &mut session.decks[deck.index()];
            deck.pos = ms_to_samples(ms);
            deck.snap.position_ms = ms;
            deck.ola_l.reset(deck.pos);
            deck.ola_r.reset(deck.pos);
        }
        let loaded = session
            .decks
            .iter()
            .filter(|d| d.snap.file_id.is_some())
            .count();
        session.workbench = if loaded >= 2 { "dual" } else { "single" }.into();
        session.preserved = false;
        session.status = "active".into();
        take_file_layer(&mut live.gate);
        refresh_sound(&mut live);
        debug_assert!(live.gate.exclusive());
        save_session(&self.store, live.session.as_ref().unwrap()).await?;
        self.publish(
            "engine.ready",
            json!({ "sessionId": live.session.as_ref().unwrap().id }),
        );
        drop(live);
        self.align_output().await;
        Ok(self.state().await)
    }

    pub async fn handoff_to_official(
        &self,
        req: HandoffOfficial,
    ) -> Result<EngineState, EngineError> {
        if req.preview == Some(false) {
            return Err(EngineError::handoff_failed(
                "试听并离开双盘需要确认。A、B 盘会保留。",
            ));
        }
        let recording = req
            .recording_id
            .clone()
            .or(req.track_id.clone())
            .or(req.original_id.clone())
            .unwrap_or_else(|| "official-preview".into());
        if let Some(base) = &self.opts.core_base {
            let body = json!({
                "recordingId": req.recording_id,
                "encryptedId": req.encrypted_id,
                "originalId": req.original_id,
                "trackId": req.track_id.clone().unwrap_or(recording.clone()),
                "sessionId": req.session_id,
                "preview": req.preview.unwrap_or(true),
                "resumePositionMs": req.resume_position_ms.unwrap_or(0),
            });
            post_json(base, "/v1/playback/hand-off/to-official", &body).await?;
        }
        let mut scrobbles = Vec::new();
        {
            let mut live = self.live.lock().await;
            if let Some(id) = &req.session_id {
                if live.session.as_ref().map(|s| &s.id != id).unwrap_or(true) {
                    return Err(EngineError::handoff_failed("没有可保留的练习。"));
                }
            }
            if let Some(session) = live.session.as_mut() {
                for deck in &mut session.decks {
                    deck.sync_pos();
                    if deck.snap.transport_playing {
                        scrobbles.push(scrobble_json(deck, Some(now_iso())));
                    }
                }
                session.preserved = true;
                session.status = "preserved".into();
            }
            self.finish_recording(&mut live).await?;
            live.gate.layer = "transitioning".into();
            live.gate.file_sounding = false;
            live.gate.official_sounding = false;
            live.gate.file_transport = false;
            live.gate.official_transport = false;
            live.gate.audio_open = false;
            live.gate.layer = "official".into();
            live.gate.official_transport = true;
            live.gate.official_sounding = true;
            live.gate.official_recording_id = Some(recording);
            live.gate.ready = false;
            debug_assert!(live.gate.exclusive());
            if let Some(session) = live.session.as_ref() {
                save_session(&self.store, session).await?;
            }
            self.publish("engineSwitching", json!({ "to": "official" }));
        }
        self.align_output().await;
        let state = self.state().await;
        self.dispatch_scrobbles(scrobbles).await;
        Ok(state)
    }

    pub async fn load_deck(
        &self,
        deck: DeckId,
        file_id: &str,
        overwrite: bool,
    ) -> Result<EngineState, EngineError> {
        reject_stream_token(file_id)?;
        {
            let live = self.live.lock().await;
            if let Some(state) = same_file_or_conflict(&live, deck, file_id, overwrite)? {
                return Ok(state);
            }
        }
        let prepared = self.prepare_file(file_id).await?;
        let mut live = self.live.lock().await;
        if let Some(state) = same_file_or_conflict(&live, deck, file_id, overwrite)? {
            return Ok(state);
        }
        let session = live
            .session
            .as_mut()
            .ok_or_else(|| EngineError::conflict("没有练习会话。"))?;
        let previous = session.decks[deck.index()].snap.file_id.clone();
        let mut scrobbles = Vec::new();
        if previous.is_some() {
            scrobbles.extend(end_deck(&mut session.decks[deck.index()]));
        }
        install_prepared(&mut session.decks[deck.index()], prepared);
        let loaded = session
            .decks
            .iter()
            .filter(|d| d.snap.file_id.is_some())
            .count();
        session.workbench = if loaded >= 2 { "dual" } else { "single" }.into();
        refresh_sound(&mut live);
        save_session(&self.store, live.session.as_ref().unwrap()).await?;
        let state = view(&live);
        drop(live);
        self.dispatch_scrobbles(scrobbles).await;
        Ok(state)
    }

    pub async fn eject_deck(&self, deck: DeckId) -> Result<EngineState, EngineError> {
        let mut scrobbles = Vec::new();
        let mut live = self.live.lock().await;
        if !live.gate.file_transport {
            return Err(EngineError::conflict("文件引擎现在不接受播控。"));
        }
        let session = live
            .session
            .as_mut()
            .ok_or_else(|| EngineError::conflict("没有练习会话。"))?;
        scrobbles.extend(end_deck(&mut session.decks[deck.index()]));
        session.decks[deck.index()] = LiveDeck::empty();
        let loaded = session
            .decks
            .iter()
            .filter(|d| d.snap.file_id.is_some())
            .count();
        session.workbench = if loaded >= 2 {
            "dual"
        } else if loaded == 1 {
            "single"
        } else {
            "single"
        }
        .into();
        if loaded < 2 {
            self.finish_recording(&mut live).await?;
        }
        refresh_sound(&mut live);
        save_session(&self.store, live.session.as_ref().unwrap()).await?;
        let state = view(&live);
        drop(live);
        self.dispatch_scrobbles(scrobbles).await;
        Ok(state)
    }

    pub async fn control(&self, op: ControlOp) -> Result<EngineState, EngineError> {
        let mut scrobbles = Vec::new();
        let mut state = {
            let mut live = self.live.lock().await;
            if !live.gate.file_transport {
                return Err(EngineError::conflict("文件引擎现在不接受播控。"));
            }
            if let ControlOp::Split { enabled } = &op {
                live.split_request = Some(*enabled);
            }
            let dual = live
                .session
                .as_ref()
                .map(|s| s.workbench == "dual")
                .unwrap_or(false);
            match &op {
                ControlOp::Crossfader { .. } | ControlOp::Sync { .. } if !dual => {
                    return Err(EngineError::conflict("只有一路文件，先补上另一路再对拍。"));
                }
                ControlOp::Play { deck }
                | ControlOp::Pause { deck }
                | ControlOp::Cue { deck }
                | ControlOp::Seek { deck, .. }
                | ControlOp::Speed { deck, .. }
                | ControlOp::Keylock { deck, .. }
                | ControlOp::Jog { deck, .. }
                | ControlOp::HotCue { deck, .. }
                | ControlOp::Loop { deck, .. }
                | ControlOp::BeatJump { deck, .. }
                | ControlOp::Quantize { deck, .. }
                | ControlOp::Sync { deck, .. }
                | ControlOp::Gain { deck, .. }
                | ControlOp::Eq { deck, .. }
                | ControlOp::Filter { deck, .. }
                | ControlOp::Fader { deck, .. }
                | ControlOp::Effect { deck, .. }
                | ControlOp::Pfl { deck, .. } => {
                    let session = live
                        .session
                        .as_ref()
                        .ok_or_else(|| EngineError::conflict("没有练习会话。"))?;
                    if session.decks[deck.index()].snap.file_id.is_none() {
                        return Err(EngineError::conflict("这一盘还没有文件。"));
                    }
                }
                ControlOp::Crossfader { .. }
                | ControlOp::CueMix { .. }
                | ControlOp::Split { .. } => {}
            }
            apply_control(live.session.as_mut().unwrap(), &op, &mut scrobbles)?;
            refresh_sound(&mut live);
            debug_assert!(live.gate.exclusive());
            save_session(&self.store, live.session.as_ref().unwrap()).await?;
            view(&live)
        };
        self.dispatch_scrobbles(scrobbles).await;
        if matches!(op, ControlOp::Split { .. }) {
            self.align_output().await;
            let fresh = self.state().await;
            state.audio_backend = fresh.audio_backend;
            state.audio_device_open = fresh.audio_device_open;
        }
        self.publish(
            "engine.state",
            serde_json::to_value(&state).unwrap_or(json!({})),
        );
        Ok(state)
    }

    /// Samples written by [`AudioPreference::Capture`]. Empty for a real device or the null clock.
    pub fn captured_output(&self) -> Vec<f32> {
        self.lock_output().copy_samples()
    }

    pub fn clear_captured_output(&self) {
        self.lock_output().clear_samples();
    }

    pub async fn render(&self, frames: usize) -> Vec<f32> {
        let mut live = self.live.lock().await;
        render_live(&mut live, frames)
    }

    fn lock_output(&self) -> std::sync::MutexGuard<'_, OutputSlot> {
        self.output.lock().unwrap_or_else(|err| err.into_inner())
    }

    fn stop_output(&self) {
        self.lock_output().stop();
    }

    async fn mark_output_closed(&self) {
        let mut live = self.live.lock().await;
        live.device_open = false;
        live.output_drives_clock = false;
        live.audio_backend = BACKEND_NULL.into();
        live.output_channels = 0;
        live.output_attempted = false;
    }

    fn start_output(&self, src_channels: usize) -> Result<OutputInfo, String> {
        let pull = engine_pull(Arc::clone(&self.live), src_channels);
        let mut slot = self.lock_output();
        match self.opts.audio {
            AudioPreference::Null => Err("空后端".into()),
            AudioPreference::Capture => {
                slot.open_capture(src_channels, pull)?;
                Ok(slot.info())
            }
            AudioPreference::Auto => {
                slot.open_device(src_channels as u16, pull)?;
                Ok(slot.info())
            }
        }
    }

    async fn output_decision(&self) -> OutputDecision {
        let live = self.live.lock().await;
        let want = live.gate.layer == "file"
            && live.gate.audio_open
            && self.opts.audio != AudioPreference::Null;
        let src_channels = route_channels(&live);
        let slot_open = self.lock_output().is_open();
        let width = src_channels as u16;
        let same = slot_open && live.device_open && live.output_channels == width;
        let failed_this_width = live.output_attempted
            && !live.device_open
            && !slot_open
            && live.output_channels == width;
        if !want {
            if slot_open || live.device_open {
                OutputDecision::Close
            } else {
                OutputDecision::Keep
            }
        } else if same || failed_this_width {
            OutputDecision::Keep
        } else {
            OutputDecision::Open { src_channels }
        }
    }

    async fn align_output(&self) {
        let _align = self.align_mu.lock().await;
        match self.output_decision().await {
            OutputDecision::Keep => {}
            OutputDecision::Close => {
                self.stop_output();
                self.mark_output_closed().await;
            }
            OutputDecision::Open { src_channels } => {
                let opened = self.start_output(src_channels);
                let mut live = self.live.lock().await;
                let still = live.gate.layer == "file"
                    && live.gate.audio_open
                    && self.opts.audio != AudioPreference::Null;
                if !still {
                    drop(live);
                    self.stop_output();
                    self.mark_output_closed().await;
                    return;
                }
                match opened {
                    Ok(info) => {
                        live.device_open = true;
                        live.output_drives_clock = true;
                        live.audio_backend = info.backend;
                        live.output_channels = info.route_channels;
                        live.output_attempted = true;
                    }
                    Err(err) => {
                        tracing::warn!("打不开本机输出设备，先用空后端继续：{err}");
                        drop(live);
                        self.stop_output();
                        let mut live = self.live.lock().await;
                        live.device_open = false;
                        live.output_drives_clock = false;
                        live.audio_backend = BACKEND_NULL.into();
                        live.output_channels = src_channels as u16;
                        live.output_attempted = true;
                    }
                }
            }
        }
    }

    pub async fn tick_20ms(&self) {
        self.align_output().await;
        let mut live = self.live.lock().await;
        let scratch = live
            .session
            .as_ref()
            .map(|session| {
                session
                    .decks
                    .iter()
                    .any(|deck| deck.scratch_left.abs() > 1e-4)
            })
            .unwrap_or(false);
        if !live.output_drives_clock && (live.gate.file_sounding || scratch) {
            let _ = render_live(&mut live, SAMPLE_RATE as usize / 50);
        }
        if live.gate.file_transport || live.gate.layer == "file" {
            let state = view(&live);
            drop(live);
            self.publish(
                "engine.state",
                serde_json::to_value(&state).unwrap_or(json!({})),
            );
        }
    }

    pub async fn analysis(&self, file_id: &str) -> Result<Value, EngineError> {
        reject_stream_token(file_id)?;
        let prepared = self.prepare_file(file_id).await?;
        let mut body = serde_json::to_value(&prepared.analysis).unwrap_or(json!({}));
        if let Some(obj) = body.as_object_mut() {
            obj.insert("fromCache".into(), json!(prepared.from_cache));
            obj.insert("fileId".into(), json!(file_id));
        }
        Ok(body)
    }

    pub async fn analysis_rows(&self) -> Result<i64, EngineError> {
        self.store.analysis_count().await
    }

    pub async fn partners(&self, file_id: &str) -> Result<Vec<Partner>, EngineError> {
        let live = self.live.lock().await;
        let reference = live.assets.get(file_id).cloned();
        let assets: Vec<AssetRecord> = live.assets.values().cloned().collect();
        drop(live);
        let (ref_bpm, ref_key) = match &reference {
            Some(asset) => (
                asset.bpm.unwrap_or(0.0),
                asset.musical_key.clone().unwrap_or_default(),
            ),
            None => (0.0, String::new()),
        };
        let mut files = Vec::new();
        let mut streams = Vec::new();
        for asset in assets {
            if asset.file_id == file_id {
                continue;
            }
            let bpm = asset.bpm.unwrap_or(0.0);
            let key = asset.musical_key.clone().unwrap_or_default();
            let bpm_delta = if ref_bpm > 0.0 && bpm > 0.0 {
                (ref_bpm - bpm).abs()
            } else {
                40.0
            };
            let key_penalty = if ref_key.is_empty() || key.is_empty() {
                1.0
            } else if camelot_compatible(&ref_key, &key) {
                0.0
            } else {
                3.0
            };
            let mut partner = Partner {
                file_id: asset.file_id.clone(),
                title: asset.title.clone(),
                artist: asset.artist.clone(),
                has_file: asset.source_kind != "stream" && !asset.is_placeholder,
                can_load_to_deck: asset.source_kind != "stream"
                    && !asset.is_placeholder
                    && asset.engine_usable,
                reason: if bpm > 0.0 && !key.is_empty() {
                    format!("BPM 接近（{ref_bpm:.0} 与 {bpm:.0}），调性 {ref_key} / {key}")
                } else {
                    "文件库里的候选".into()
                },
                blocked_label: None,
                play_count: None,
                last_heard_at: None,
            };
            if !partner.can_load_to_deck {
                partner.blocked_label = Some(PARTNER_NEEDS_FILE.to_string());
                partner.has_file = false;
            }
            if let Some(base) = &self.opts.nolan_base {
                if let Ok(stats) = fetch_stats(base, &asset.file_id).await {
                    if let Some(count) = stats.get("listenCount").and_then(|v| v.as_i64()) {
                        partner.play_count = Some(count);
                        if count > 0 {
                            partner.reason.push_str(&format!("，近期听过 {count} 次"));
                        }
                    }
                    if let Some(when) = stats.get("lastHeardAt").and_then(|v| v.as_str()) {
                        partner.last_heard_at = Some(when.to_string());
                    }
                }
            }
            let score =
                bpm_delta + key_penalty * 8.0 - partner.play_count.unwrap_or(0) as f32 * 0.15;
            if partner.can_load_to_deck {
                files.push((score, partner));
            } else {
                streams.push((score, partner));
            }
        }
        files.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        streams.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
        let mut out: Vec<Partner> = files
            .into_iter()
            .take(3)
            .map(|(_, partner)| partner)
            .collect();
        if out.len() < 2 {
            for (_, partner) in streams {
                if out.len() >= 3 {
                    break;
                }
                out.push(partner);
            }
        }
        out.truncate(3);
        Ok(out)
    }

    pub async fn save_recipe(
        &self,
        session_id: Option<String>,
        name: Option<String>,
        actions: Value,
    ) -> Result<Value, EngineError> {
        let id = new_id("recipe");
        let body = json!({
            "id": id,
            "sessionId": session_id,
            "name": name,
            "actions": actions,
            "createdAt": now_ms(),
        });
        self.store
            .put_recipe(&id, session_id.as_deref(), &body.to_string(), now_ms())
            .await?;
        Ok(body)
    }

    pub async fn list_recipes(&self) -> Result<Vec<Value>, EngineError> {
        let rows = self.store.list_recipes().await?;
        Ok(rows
            .into_iter()
            .filter_map(|row| serde_json::from_str(&row).ok())
            .collect())
    }

    pub async fn replay_recipe(&self, id: &str) -> Result<EngineState, EngineError> {
        let body = self
            .store
            .recipe(id)
            .await?
            .ok_or_else(|| EngineError::conflict("没有这个配方。"))?;
        let value: Value =
            serde_json::from_str(&body).map_err(|err| EngineError::storage(err.to_string()))?;
        let mut live = self.live.lock().await;
        if !live.gate.file_transport {
            return Err(EngineError::conflict("文件引擎现在不接受播控。"));
        }
        let session = live
            .session
            .as_mut()
            .ok_or_else(|| EngineError::conflict("没有练习会话。"))?;
        if let Some(actions) = value.get("actions").and_then(|v| v.as_array()) {
            for action in actions {
                if action.get("op").and_then(|v| v.as_str()) == Some("hotcue") {
                    let deck = action.get("deck").and_then(|v| v.as_str()).unwrap_or("A");
                    let index = action.get("index").and_then(|v| v.as_u64()).unwrap_or(1) as usize;
                    let position = action
                        .get("positionMs")
                        .and_then(|v| v.as_f64())
                        .unwrap_or(0.0);
                    let deck_index = if deck == "B" { 1 } else { 0 };
                    if (1..=8).contains(&index) {
                        session.decks[deck_index].snap.hot_cues[index - 1] = Some(position);
                    }
                }
            }
        }
        save_session(&self.store, live.session.as_ref().unwrap()).await?;
        Ok(view(&live))
    }

    pub async fn recording(&self, action: &str, session_id: &str) -> Result<Value, EngineError> {
        let mut live = self.live.lock().await;
        let dual = live
            .session
            .as_ref()
            .map(|session| {
                session.id == session_id
                    && session.workbench == "dual"
                    && session.decks.iter().all(|d| d.snap.file_id.is_some())
            })
            .unwrap_or(false);
        if action == "start" {
            if !dual || live.gate.layer != "file" {
                return Err(EngineError::conflict(
                    "完整练习录音只录文件引擎主输出，且当时 A、B 都是文件。",
                ));
            }
            let id = new_id("rec");
            live.recording = Some(ActiveRecording {
                id: id.clone(),
                session_id: session_id.to_string(),
                samples: Vec::new(),
                started_at: now_ms(),
            });
            self.store
                .put_recording(&id, session_id, "", 0, "recording", now_ms(), None)
                .await?;
            return Ok(json!({ "id": id, "status": "recording" }));
        }
        if action == "stop" {
            let rec = live
                .recording
                .take()
                .ok_or_else(|| EngineError::conflict("没有正在进行的录音。"))?;
            let frames = rec.samples.len() / 2;
            let path = self.recording_path(&rec.id);
            write_wav_stereo(&path, SAMPLE_RATE, &rec.samples)
                .map_err(|err| EngineError::storage(format!("录音写入失败：{err}")))?;
            self.store
                .put_recording(
                    &rec.id,
                    &rec.session_id,
                    &path.display().to_string(),
                    frames as i64,
                    "ready",
                    rec.started_at,
                    Some(now_ms()),
                )
                .await?;
            return Ok(json!({
                "id": rec.id,
                "status": "ready",
                "path": path.display().to_string(),
                "frames": frames,
            }));
        }
        Err(EngineError::conflict("录音动作是 start 或 stop。"))
    }

    pub async fn list_recordings(&self) -> Result<Vec<Value>, EngineError> {
        let rows = self.store.list_recordings().await?;
        Ok(rows
            .into_iter()
            .map(|(id, session_id, path, frames, status)| {
                json!({
                    "id": id,
                    "sessionId": session_id,
                    "path": path,
                    "frames": frames,
                    "status": status,
                })
            })
            .collect())
    }

    pub async fn request_stems(&self, file_id: &str) -> Result<Value, EngineError> {
        reject_stream_token(file_id)?;
        let known = {
            let live = self.live.lock().await;
            match live.assets.get(file_id) {
                Some(asset) if asset.source_kind == "stream" => {
                    return Err(EngineError::stream_rejected())
                }
                Some(asset) if asset.is_placeholder => {
                    return Err(EngineError::file_missing(
                        "文件缺失或仍是云盘占位，等它下到这台电脑再练。",
                    ));
                }
                Some(_) => true,
                None => false,
            }
        };
        if !known {
            return Err(EngineError::file_missing("文件库里没有这个 fileId。"));
        }
        let before = {
            let live = self.live.lock().await;
            live.session.as_ref().map(|session| {
                session
                    .decks
                    .iter()
                    .map(|deck| deck.snap.file_id.clone())
                    .collect::<Vec<_>>()
            })
        };
        let body = json!({
            "fileId": file_id,
            "status": "deferred",
            "model": "deferred",
            "code": "STEMS_UNAVAILABLE",
            "message": "分轨没做成，先用普通双盘练习。",
        });
        self.store
            .put_stem(file_id, &body.to_string(), now_ms())
            .await?;
        let after = {
            let live = self.live.lock().await;
            live.session.as_ref().map(|session| {
                session
                    .decks
                    .iter()
                    .map(|deck| deck.snap.file_id.clone())
                    .collect::<Vec<_>>()
            })
        };
        if before != after {
            return Err(EngineError::conflict("分轨请求不应改动已加载的盘。"));
        }
        Err(EngineError::stems_unavailable())
    }

    pub async fn progress(&self) -> Progress {
        self.live.lock().await.progress.clone()
    }

    pub async fn pending_scrobble_count(&self) -> Result<usize, EngineError> {
        Ok(self.store.pending_scrobbles().await?.len())
    }

    pub async fn flush_scrobbles(&self) -> Result<usize, EngineError> {
        let Some(base) = self.opts.nolan_base.clone() else {
            return Ok(0);
        };
        let pending = self.store.pending_scrobbles().await?;
        let mut delivered = 0;
        for (id, body) in pending {
            if post_raw(&base, "/v1/listen/events/scrobble", &body)
                .await
                .is_ok()
            {
                self.store.mark_scrobble(id).await?;
                delivered += 1;
            }
        }
        Ok(delivered)
    }

    async fn prepare_file(&self, file_id: &str) -> Result<Prepared, EngineError> {
        let known = {
            let live = self.live.lock().await;
            live.assets.get(file_id).cloned()
        };
        let asset = match known {
            Some(asset) => asset,
            None => {
                let resolved = self.resolve_library_asset(file_id).await?;
                // A cloud placeholder may materialize later. Don't cache that miss.
                if resolved.engine_usable
                    && !resolved.is_placeholder
                    && resolved.source_kind != "stream"
                {
                    self.register_asset(resolved.clone()).await?;
                }
                resolved
            }
        };
        if asset.source_kind == "stream" || asset.path.as_deref().is_some_and(is_stream_token) {
            return Err(EngineError::stream_rejected());
        }
        if asset.is_placeholder {
            return Err(EngineError::file_missing(
                "文件缺失或仍是云盘占位，等它下到这台电脑再练。",
            ));
        }
        if !asset.engine_usable {
            return Err(EngineError::format_unsupported());
        }
        let path = asset.path.clone().ok_or_else(|| {
            EngineError::file_missing("文件缺失或仍是云盘占位，等它下到这台电脑再练。")
        })?;
        let path_buf = PathBuf::from(&path);
        let hash = hash_file(&path_buf)?;
        let cached = self.store.get_analysis(&hash).await?;
        let pcm = {
            let path_buf = path_buf.clone();
            tokio::task::spawn_blocking(move || decode_file(&path_buf))
                .await
                .map_err(|err| EngineError::storage(err.to_string()))??
        };
        let (analysis, from_cache) = if let Some(body) = cached {
            (
                serde_json::from_str(&body).map_err(|err| EngineError::storage(err.to_string()))?,
                true,
            )
        } else {
            let analysis = analyze(&pcm, &hash);
            let body = serde_json::to_string(&analysis)
                .map_err(|err| EngineError::storage(err.to_string()))?;
            self.store
                .put_analysis(&hash, file_id, &body, now_ms())
                .await?;
            (analysis, false)
        };
        Ok(Prepared {
            asset,
            pcm: Arc::new(pcm),
            analysis,
            from_cache,
        })
    }

    /// Map a Hayden library asset id onto a local path.
    ///
    /// The practice desk lists `GET /v1/library/assets` (core) and then calls
    /// hand-off / load with that id. Core never sends the path to the page, and
    /// this engine's own asset table is not filled by import.
    async fn resolve_library_asset(&self, file_id: &str) -> Result<AssetRecord, EngineError> {
        let Some(db) = self.opts.library_db.clone() else {
            return Err(EngineError::file_missing("文件库里没有这个 fileId。"));
        };
        match read_library_asset(&db, file_id).await? {
            Some(asset) => {
                tracing::debug!(file_id, "resolved library asset for load-to-deck");
                Ok(asset)
            }
            None => Err(EngineError::file_missing("文件库里没有这个 fileId。")),
        }
    }

    async fn finish_recording(&self, live: &mut Live) -> Result<(), EngineError> {
        let Some(rec) = live.recording.take() else {
            return Ok(());
        };
        let frames = rec.samples.len() / 2;
        let path = self.recording_path(&rec.id);
        write_wav_stereo(&path, SAMPLE_RATE, &rec.samples)
            .map_err(|err| EngineError::storage(format!("录音写入失败：{err}")))?;
        self.store
            .put_recording(
                &rec.id,
                &rec.session_id,
                &path.display().to_string(),
                frames as i64,
                "ready",
                rec.started_at,
                Some(now_ms()),
            )
            .await?;
        Ok(())
    }

    fn recording_path(&self, id: &str) -> PathBuf {
        let dir = self.db_path.parent().unwrap_or_else(|| Path::new("."));
        dir.join("recordings").join(format!("{id}.wav"))
    }

    async fn dispatch_scrobbles(&self, events: Vec<Value>) {
        for event in events {
            let body = event.to_string();
            let delivered = if let Some(base) = &self.opts.nolan_base {
                post_raw(base, "/v1/listen/events/scrobble", &body)
                    .await
                    .is_ok()
            } else {
                false
            };
            if !delivered {
                let _ = self.store.enqueue_scrobble(&body, now_ms()).await;
            }
        }
    }

    fn publish(&self, kind: &str, data: Value) {
        let _ = self
            .events
            .send(json!({ "type": kind, "data": data }).to_string());
    }
}

fn install_prepared(deck: &mut LiveDeck, prepared: Prepared) {
    let mut snap = DeckSnap::default();
    snap.file_id = Some(prepared.asset.file_id);
    snap.path = prepared.asset.path.clone();
    snap.title = prepared.asset.title;
    snap.artist = prepared.asset.artist;
    snap.content_hash = Some(prepared.analysis.content_hash.clone());
    snap.duration_ms = prepared.pcm.duration_ms();
    snap.bpm = Some(prepared.analysis.bpm);
    snap.musical_key = Some(prepared.analysis.key.clone());
    snap.key_name = Some(prepared.analysis.key_name.clone());
    snap.analysis_status = "ready".into();
    if let Some(bpm) = prepared.asset.bpm {
        if (prepared.analysis.bpm - bpm).abs() > 8.0 {
            snap.bpm = Some(bpm);
        }
    }
    *deck = LiveDeck::from_snap(snap, Some(prepared.pcm), Some(prepared.analysis));
}

fn new_session(primary: DeckId) -> LiveSession {
    LiveSession {
        id: new_id("ses"),
        status: "active".into(),
        preserved: false,
        workbench: "single".into(),
        primary,
        teach_step: 0,
        steps_completed: 0,
        sync_hand_practiced: false,
        cue_mix: 0.0,
        master_gain: 1.0,
        cue_gain: db_to_lin(CUE_GAIN_DB),
        crossfader: 0.5,
        decks: [LiveDeck::empty(), LiveDeck::empty()],
        created_at: now_ms(),
        updated_at: now_ms(),
    }
}

fn take_file_layer(gate: &mut Gate) {
    gate.layer = "file".into();
    gate.official_sounding = false;
    gate.official_transport = false;
    gate.official_recording_id = None;
    gate.file_transport = true;
    gate.audio_open = true;
    gate.ready = true;
}

enum OutputDecision {
    Keep,
    Close,
    Open { src_channels: usize },
}

fn route_channels(live: &Live) -> usize {
    match route_of(live).0 {
        OutputRoute::SplitLr => 2,
        OutputRoute::MainAndPhones => 4,
    }
}

fn should_render(live: &Live) -> bool {
    if live.gate.layer != "file" || !live.gate.file_transport || !live.gate.audio_open {
        return false;
    }
    if live.gate.file_sounding {
        return true;
    }
    live.session
        .as_ref()
        .map(|session| {
            session
                .decks
                .iter()
                .any(|deck| deck.scratch_left.abs() > 1e-4)
        })
        .unwrap_or(false)
}

fn engine_pull(live: Arc<Mutex<Live>>, src_channels: usize) -> impl FnMut(usize) -> Pull + Send {
    let src_channels = src_channels.max(1);
    move |frames: usize| {
        let frames = frames.max(1);
        let Ok(mut live) = live.try_lock() else {
            return Pull::Busy;
        };
        if !should_render(&live) {
            return Pull::Idle;
        }
        let rendered = render_live(&mut live, frames);
        let need = frames * src_channels;
        if rendered.len() == need {
            Pull::Block(rendered)
        } else {
            let mut out = vec![0.0f32; need];
            let n = need.min(rendered.len());
            out[..n].copy_from_slice(&rendered[..n]);
            Pull::Block(out)
        }
    }
}

/// `Ok(Some)` means the deck already has this file (hand-off, then load).
/// `Ok(None)` means the caller should decode and install.
fn same_file_or_conflict(
    live: &Live,
    deck: DeckId,
    file_id: &str,
    overwrite: bool,
) -> Result<Option<EngineState>, EngineError> {
    if live.gate.layer != "file" || !live.gate.file_transport {
        return Err(EngineError::conflict(
            "先经过 hand-off 进入文件层，再加载另一路。",
        ));
    }
    let session = live
        .session
        .as_ref()
        .ok_or_else(|| EngineError::conflict("没有练习会话。"))?;
    match session.decks[deck.index()].snap.file_id.as_deref() {
        Some(current) if current == file_id => Ok(Some(view(live))),
        Some(_) if !overwrite => Err(EngineError::conflict("默认不覆盖正在练的那一路。")),
        _ => Ok(None),
    }
}

fn refresh_sound(live: &mut Live) {
    if live.gate.layer != "file" || !live.gate.file_transport {
        live.gate.file_sounding = false;
        return;
    }
    let playing = live
        .session
        .as_ref()
        .map(|session| session.decks.iter().any(|deck| deck.snap.transport_playing))
        .unwrap_or(false);
    live.gate.file_sounding = playing;
    live.gate.official_sounding = false;
    live.gate.official_transport = false;
}

fn current_mut<'a>(live: &'a mut Live, id: &str) -> Result<&'a mut LiveSession, EngineError> {
    match live.session.as_mut() {
        Some(session) if session.id == id => Ok(session),
        Some(_) => Err(EngineError::conflict("没有这场练习。")),
        None => Err(EngineError::conflict("没有这场练习。")),
    }
}

fn apply_control(
    session: &mut LiveSession,
    op: &ControlOp,
    scrobbles: &mut Vec<Value>,
) -> Result<(), EngineError> {
    match op {
        ControlOp::Play { deck } => {
            let deck = &mut session.decks[deck.index()];
            if deck.snap.quantize {
                if let Some(bpm) = deck.snap.bpm {
                    deck.snap.position_ms = snap_ms(deck.snap.position_ms, bpm, true);
                    deck.pos = ms_to_samples(deck.snap.position_ms);
                    deck.ola_l.reset(deck.pos);
                    deck.ola_r.reset(deck.pos);
                }
            }
            if !deck.snap.transport_playing {
                deck.snap.transport_playing = true;
                deck.snap.play_session_id = Some(new_id("play"));
                deck.snap.play_started_at = Some(now_iso());
                deck.snap.heard_ms = 0;
                scrobbles.push(scrobble_json(deck, None));
            }
        }
        ControlOp::Pause { deck } => {
            let deck = &mut session.decks[deck.index()];
            if deck.snap.transport_playing {
                deck.sync_pos();
                deck.snap.transport_playing = false;
                scrobbles.push(scrobble_json(deck, Some(now_iso())));
            }
        }
        ControlOp::Cue { deck } => {
            let deck = &mut session.decks[deck.index()];
            if deck.snap.transport_playing {
                deck.snap.transport_playing = false;
                if let Some(cue) = deck.snap.main_cue_ms {
                    deck.snap.position_ms = cue;
                    deck.pos = ms_to_samples(cue);
                }
                deck.ola_l.reset(deck.pos);
                deck.ola_r.reset(deck.pos);
                scrobbles.push(scrobble_json(deck, Some(now_iso())));
            } else {
                let pos = snap_ms(
                    deck.snap.position_ms,
                    deck.snap.bpm.unwrap_or(0.0),
                    deck.snap.quantize,
                );
                deck.snap.main_cue_ms = Some(pos);
                deck.snap.position_ms = pos;
                deck.pos = ms_to_samples(pos);
            }
        }
        ControlOp::Seek { deck, position_ms } => {
            let deck = &mut session.decks[deck.index()];
            let pos = snap_ms(
                *position_ms,
                deck.snap.bpm.unwrap_or(0.0),
                deck.snap.quantize,
            );
            deck.snap.position_ms = pos;
            deck.pos = ms_to_samples(pos);
            deck.ola_l.reset(deck.pos);
            deck.ola_r.reset(deck.pos);
        }
        ControlOp::Speed { deck, speed } => {
            session.decks[deck.index()].snap.speed = speed.clamp(0.5, 2.0);
        }
        ControlOp::Keylock { deck, enabled } => {
            let deck = &mut session.decks[deck.index()];
            deck.snap.keylock = *enabled;
            deck.ola_l.reset(deck.pos);
            deck.ola_r.reset(deck.pos);
        }
        ControlOp::Jog {
            deck,
            displacement_ms,
            scratch,
        } => {
            let deck = &mut session.decks[deck.index()];
            let delta = ms_to_samples(*displacement_ms);
            if *scratch || !deck.snap.transport_playing {
                deck.scratch_left += delta;
            } else {
                deck.pos += delta;
                deck.sync_pos();
            }
        }
        ControlOp::HotCue {
            deck,
            index,
            action,
        } => {
            if !(1..=8).contains(index) {
                return Err(EngineError::conflict("Hot Cue 是 1 到 8。"));
            }
            let deck = &mut session.decks[deck.index()];
            let slot = (*index - 1) as usize;
            match action.as_str() {
                "set" => {
                    let pos = snap_ms(
                        deck.snap.position_ms,
                        deck.snap.bpm.unwrap_or(0.0),
                        deck.snap.quantize,
                    );
                    deck.snap.hot_cues[slot] = Some(pos);
                }
                "jump" => {
                    let Some(pos) = deck.snap.hot_cues[slot] else {
                        return Err(EngineError::conflict("这个 Hot Cue 还空着。"));
                    };
                    deck.snap.position_ms = pos;
                    deck.pos = ms_to_samples(pos);
                    deck.ola_l.reset(deck.pos);
                    deck.ola_r.reset(deck.pos);
                }
                "clear" => deck.snap.hot_cues[slot] = None,
                _ => return Err(EngineError::conflict("Hot Cue 动作是 set、jump 或 clear。")),
            }
        }
        ControlOp::Loop {
            deck,
            action,
            beats,
        } => {
            let deck = &mut session.decks[deck.index()];
            let bpm = deck.snap.bpm.unwrap_or(120.0);
            let beat_ms = 60_000.0 / bpm as f64;
            match action.as_str() {
                "beats" => {
                    let n = beats.unwrap_or(4).clamp(1, 32) as f64;
                    let start = snap_ms(deck.snap.position_ms, bpm, deck.snap.quantize);
                    deck.snap.loop_region = Some(LoopRegion {
                        start_ms: start,
                        end_ms: start + n * beat_ms,
                        active: true,
                    });
                }
                "in" => {
                    let start = snap_ms(deck.snap.position_ms, bpm, deck.snap.quantize);
                    let end = deck
                        .snap
                        .loop_region
                        .as_ref()
                        .map(|r| r.end_ms)
                        .unwrap_or(start + 4.0 * beat_ms);
                    deck.snap.loop_region = Some(LoopRegion {
                        start_ms: start,
                        end_ms: end.max(start + 10.0),
                        active: false,
                    });
                }
                "out" => {
                    let end = snap_ms(deck.snap.position_ms, bpm, deck.snap.quantize);
                    let start = deck
                        .snap
                        .loop_region
                        .as_ref()
                        .map(|r| r.start_ms)
                        .unwrap_or(0.0);
                    deck.snap.loop_region = Some(LoopRegion {
                        start_ms: start.min(end),
                        end_ms: end.max(start + 10.0),
                        active: true,
                    });
                }
                "double" => {
                    if let Some(region) = deck.snap.loop_region.as_mut() {
                        let len = region.end_ms - region.start_ms;
                        region.end_ms = region.start_ms + len * 2.0;
                    }
                }
                "half" => {
                    if let Some(region) = deck.snap.loop_region.as_mut() {
                        let len = (region.end_ms - region.start_ms) * 0.5;
                        region.end_ms = region.start_ms + len.max(10.0);
                    }
                }
                "exit" => {
                    if let Some(region) = deck.snap.loop_region.as_mut() {
                        region.active = false;
                    }
                }
                _ => return Err(EngineError::conflict("循环动作无法识别。")),
            }
        }
        ControlOp::BeatJump { deck, beats } => {
            let deck = &mut session.decks[deck.index()];
            let bpm = deck.snap.bpm.unwrap_or(120.0);
            let beat_ms = 60_000.0 / bpm as f64;
            let mut pos = deck.snap.position_ms + (*beats as f64) * beat_ms;
            pos = snap_ms(pos, bpm, deck.snap.quantize);
            deck.snap.position_ms = pos.max(0.0);
            deck.pos = ms_to_samples(deck.snap.position_ms);
            deck.ola_l.reset(deck.pos);
            deck.ola_r.reset(deck.pos);
        }
        ControlOp::Quantize { deck, enabled } => {
            session.decks[deck.index()].snap.quantize = *enabled;
        }
        ControlOp::Sync { deck, enabled } => {
            session.decks[deck.index()].snap.sync = *enabled;
            if *enabled {
                align_sync(session, deck.index(), true);
            }
        }
        ControlOp::Gain { deck, value } => {
            session.decks[deck.index()].snap.gain = value.clamp(0.0, 2.0);
        }
        ControlOp::Eq { deck, band, value } => {
            let deck = &mut session.decks[deck.index()];
            let value = value.clamp(0.0, 1.0);
            match band.as_str() {
                "high" | "hi" => deck.snap.eq_hi = value,
                "mid" => deck.snap.eq_mid = value,
                "low" => deck.snap.eq_low = value,
                _ => return Err(EngineError::conflict("EQ 频段是 high、mid 或 low。")),
            }
        }
        ControlOp::Filter { deck, value } => {
            session.decks[deck.index()].snap.filter = value.clamp(0.0, 1.0);
        }
        ControlOp::Fader { deck, value } => {
            session.decks[deck.index()].snap.fader = value.clamp(0.0, 1.0);
        }
        ControlOp::Crossfader { value } => {
            session.crossfader = value.clamp(0.0, 1.0);
        }
        ControlOp::Effect {
            deck,
            kind,
            enabled,
            amount,
        } => {
            let deck = &mut session.decks[deck.index()];
            deck.snap.effect_kind = kind.clone();
            deck.snap.effect_enabled = *enabled;
            if let Some(amount) = amount {
                deck.snap.effect_amount = amount.clamp(0.0, 1.0);
            }
        }
        ControlOp::Pfl { deck, enabled } => {
            session.decks[deck.index()].snap.pfl = *enabled;
        }
        ControlOp::CueMix { value } => {
            session.cue_mix = value.clamp(0.0, 1.0);
        }
        ControlOp::Split { enabled } => {
            let _ = enabled;
        }
    }
    if let ControlOp::Split { enabled } = op {
        let _ = (session, enabled);
    }
    Ok(())
}

fn align_sync(session: &mut LiveSession, index: usize, full: bool) {
    let other = 1 - index;
    let Some(bpm_self) = session.decks[index].snap.bpm else {
        return;
    };
    let Some(bpm_other) = session.decks[other].snap.bpm else {
        return;
    };
    if bpm_self <= 1.0 || bpm_other <= 1.0 {
        return;
    }
    let speed_other = session.decks[other].snap.speed;
    let target = (bpm_other * speed_other) / bpm_self;
    session.decks[index].snap.speed = target.clamp(0.5, 2.0);
    let phase_other = beat_phase(
        session.decks[other].snap.position_ms,
        bpm_other * speed_other,
    );
    let phase_self = beat_phase(
        session.decks[index].snap.position_ms,
        bpm_self * session.decks[index].snap.speed,
    );
    let err = phase_error(phase_other, phase_self);
    let beat_ms = 60_000.0 / (bpm_self as f64 * session.decks[index].snap.speed as f64);
    let scale = if full { 1.0 } else { 0.35 };
    session.decks[index].snap.position_ms =
        (session.decks[index].snap.position_ms - err * beat_ms * scale).max(0.0);
    session.decks[index].pos = ms_to_samples(session.decks[index].snap.position_ms);
    session.decks[index].ola_l.reset(session.decks[index].pos);
    session.decks[index].ola_r.reset(session.decks[index].pos);
}

fn render_live(live: &mut Live, frames: usize) -> Vec<f32> {
    let frames = frames.max(1);
    let mut master = vec![0.0f32; frames * 2];
    let mut cue = vec![0.0f32; frames * 2];
    let mut deck_level = [0.0f32; 2];
    if live.gate.file_transport {
        if let Some(session) = live.session.as_mut() {
            for index in 0..2 {
                if session.decks[index].snap.sync {
                    align_sync(session, index, false);
                }
            }
            let (gain_a, gain_b) = crossfade_gains(session.crossfader);
            let cross = [gain_a, gain_b];
            for index in 0..2 {
                let deck = &mut session.decks[index];
                if deck.pcm.is_none() {
                    continue;
                }
                let scratching = deck.scratch_left.abs() > 1e-4;
                if !deck.snap.transport_playing && !scratching {
                    continue;
                }
                let pcm = deck.pcm.clone().unwrap();
                let (left, right) = if scratching {
                    let start = deck.pos;
                    let end = (deck.pos + deck.scratch_left).max(0.0);
                    let mut left = vec![0.0f32; frames];
                    let mut right = vec![0.0f32; frames];
                    for i in 0..frames {
                        let pos = start + (end - start) * (i as f64 / frames as f64);
                        left[i] = pcm.read(0, pos);
                        right[i] = pcm.read(1, pos);
                    }
                    deck.pos = end;
                    deck.scratch_left = 0.0;
                    deck.ola_l.reset(deck.pos);
                    deck.ola_r.reset(deck.pos);
                    deck.sync_pos();
                    (left, right)
                } else {
                    let speed = deck.snap.speed as f64;
                    let keylock = deck.snap.keylock;
                    let start = deck.pos;
                    let left =
                        render_channel(&pcm, 0, start, frames, speed, keylock, &mut deck.ola_l);
                    let right =
                        render_channel(&pcm, 1, start, frames, speed, keylock, &mut deck.ola_r);
                    deck.pos = start + frames as f64 * speed;
                    if let Some(region) = deck.snap.loop_region.clone() {
                        if region.active {
                            let start_s = ms_to_samples(region.start_ms);
                            let end_s = ms_to_samples(region.end_ms);
                            let len = end_s - start_s;
                            if len > 1.0 && deck.pos >= end_s {
                                deck.pos = start_s + (deck.pos - end_s) % len;
                                deck.ola_l.reset(deck.pos);
                                deck.ola_r.reset(deck.pos);
                            }
                        }
                    }
                    deck.sync_pos();
                    deck.snap.heard_ms += (frames as f64 * 1000.0 / SAMPLE_RATE as f64) as i64;
                    (left, right)
                };
                let mut wet_l = left;
                let mut wet_r = right;
                let low = eq_gain(deck.snap.eq_low);
                let mid = eq_gain(deck.snap.eq_mid);
                let high = eq_gain(deck.snap.eq_hi);
                let sr = SAMPLE_RATE as f32;
                for i in 0..frames {
                    let mut l = wet_l[i] * deck.snap.gain;
                    let mut r = wet_r[i] * deck.snap.gain;
                    l = deck.band_l.process(l, low, mid, high, sr);
                    r = deck.band_r.process(r, low, mid, high, sr);
                    l = deck.filter_l.process(l, deck.snap.filter, sr);
                    r = deck.filter_r.process(r, deck.snap.filter, sr);
                    if deck.snap.effect_enabled {
                        match deck.snap.effect_kind.as_str() {
                            "echo" => {
                                l = deck.echo_l.process(l, deck.snap.effect_amount);
                                r = deck.echo_r.process(r, deck.snap.effect_amount);
                            }
                            "reverb" => {
                                l = deck.reverb_l.process(l, deck.snap.effect_amount);
                                r = deck.reverb_r.process(r, deck.snap.effect_amount);
                            }
                            _ => {}
                        }
                    }
                    wet_l[i] = l;
                    wet_r[i] = r;
                }
                if deck.snap.pfl {
                    for i in 0..frames {
                        cue[i * 2] += wet_l[i];
                        cue[i * 2 + 1] += wet_r[i];
                    }
                }
                let fader = deck.snap.fader * cross[index];
                let mut energy = 0.0f32;
                for i in 0..frames {
                    let l = wet_l[i] * fader;
                    let r = wet_r[i] * fader;
                    master[i * 2] += l;
                    master[i * 2 + 1] += r;
                    energy += l * l + r * r;
                }
                deck_level[index] = (energy / frames as f32).sqrt();
            }
        }
    }
    if let Some(rec) = live.recording.as_mut() {
        if live.gate.file_sounding {
            rec.samples.extend_from_slice(&master);
        }
    }
    let (route, _, _) = route_of(live);
    let params = split_params(live);
    let out = route_block(route, &master, &cue, &params);
    let master_energy = master.iter().map(|s| s * s).sum::<f32>() / frames.max(1) as f32;
    let cue_energy = cue.iter().map(|s| s * s).sum::<f32>() / frames.max(1) as f32;
    live.levels = LevelView {
        master: master_energy.sqrt(),
        cue: cue_energy.sqrt(),
        a: deck_level[0],
        b: deck_level[1],
    };
    out
}

fn split_params(live: &Live) -> SplitCueParams {
    let (cue_mix, master_gain, cue_gain) = live
        .session
        .as_ref()
        .map(|session| (session.cue_mix, session.master_gain, session.cue_gain))
        .unwrap_or((0.0, 1.0, db_to_lin(CUE_GAIN_DB)));
    SplitCueParams {
        cue_mix,
        master_gain,
        cue_gain,
    }
}

fn route_of(live: &Live) -> (OutputRoute, bool, bool) {
    let request = if live.devices.output_count >= 2 || live.devices.max_channels >= 4 {
        live.split_request
    } else {
        Some(true)
    };
    choose_route(live.devices, request)
}

fn view(live: &Live) -> EngineState {
    let (route, split_enabled, split_locked) = route_of(live);
    let session = live.session.as_ref();
    let dual = session.map(|s| s.workbench == "dual").unwrap_or(false);
    let preserved = session.map(|s| s.preserved).unwrap_or(false);
    let decks = DeckPair {
        a: deck_view(session.map(|s| &s.decks[0])),
        b: deck_view(session.map(|s| &s.decks[1])),
    };
    EngineState {
        started: session.is_some() && live.gate.layer == "file",
        engine_running: live.gate.audio_open && live.gate.layer == "file",
        audio_device_open: live.device_open,
        audio_backend: live.audio_backend.clone(),
        buffer_ms: BUFFER_MS,
        sample_rate: SAMPLE_RATE,
        decoder: "symphonia+ffmpeg".into(),
        ffmpeg: live.ffmpeg.clone(),
        layer: live.gate.layer.clone(),
        file_sounding: live.gate.file_sounding,
        official_sounding: live.gate.official_sounding,
        file_accepts_transport: live.gate.file_transport,
        official_accepts_transport: live.gate.official_transport,
        official_recording_id: live.gate.official_recording_id.clone(),
        dual_deck: dual,
        mixer_active: dual,
        dual_waveform: dual,
        teach_enabled: dual,
        preserved,
        session_id: session.map(|s| s.id.clone()),
        workbench: session
            .map(|s| s.workbench.clone())
            .unwrap_or_else(|| "none".into()),
        teach_step: session.map(|s| s.teach_step).unwrap_or(0),
        steps_completed: session.map(|s| s.steps_completed).unwrap_or(0),
        sync_hand_practiced: session.map(|s| s.sync_hand_practiced).unwrap_or(false),
        route: route.as_str().into(),
        split_enabled,
        split_locked,
        split_note: SPLIT_NOTE.into(),
        cue_mix: session.map(|s| s.cue_mix).unwrap_or(0.0),
        cue_gain_db: lin_to_db(
            session
                .map(|s| s.cue_gain)
                .unwrap_or(db_to_lin(CUE_GAIN_DB)),
        ),
        master_gain: session.map(|s| s.master_gain).unwrap_or(1.0),
        crossfader: session.map(|s| s.crossfader).unwrap_or(0.5),
        phase: session.map(phase_of).unwrap_or(PhaseView {
            error_beats: 0.0,
            lead: "aligned".into(),
        }),
        levels: live.levels.clone(),
        decks,
        ready: live.gate.ready,
    }
}

fn deck_view(deck: Option<&LiveDeck>) -> DeckView {
    let Some(deck) = deck else {
        return empty_deck_view();
    };
    let peaks = deck
        .analysis
        .as_ref()
        .map(|a| a.peaks.clone())
        .unwrap_or_default();
    let beat_grid = deck
        .analysis
        .as_ref()
        .map(|a| a.beat_grid.clone())
        .unwrap_or_default();
    DeckView {
        file_id: deck.snap.file_id.clone(),
        title: deck.snap.title.clone(),
        artist: deck.snap.artist.clone(),
        playing: deck.snap.transport_playing,
        position_ms: deck.snap.position_ms,
        duration_ms: deck.snap.duration_ms,
        bpm: deck.snap.bpm,
        key: deck.snap.musical_key.clone(),
        key_name: deck.snap.key_name.clone(),
        speed: deck.snap.speed,
        keylock: deck.snap.keylock,
        gain: deck.snap.gain,
        eq: EqView {
            high: deck.snap.eq_hi,
            mid: deck.snap.eq_mid,
            low: deck.snap.eq_low,
        },
        filter: deck.snap.filter,
        fader: deck.snap.fader,
        pfl: deck.snap.pfl,
        quantize: deck.snap.quantize,
        sync: deck.snap.sync,
        main_cue_ms: deck.snap.main_cue_ms,
        hot_cues: deck
            .snap
            .hot_cues
            .iter()
            .enumerate()
            .filter_map(|(index, pos)| {
                pos.map(|position_ms| HotCueView {
                    index: (index + 1) as u8,
                    position_ms,
                })
            })
            .collect(),
        loop_region: deck.snap.loop_region.clone(),
        analysis_status: deck.snap.analysis_status.clone(),
        waveform: WaveformView { peaks, beat_grid },
    }
}

fn empty_deck_view() -> DeckView {
    DeckView {
        file_id: None,
        title: String::new(),
        artist: String::new(),
        playing: false,
        position_ms: 0.0,
        duration_ms: 0.0,
        bpm: None,
        key: None,
        key_name: None,
        speed: 1.0,
        keylock: true,
        gain: 1.0,
        eq: EqView {
            high: 0.5,
            mid: 0.5,
            low: 0.5,
        },
        filter: 0.5,
        fader: 1.0,
        pfl: false,
        quantize: true,
        sync: false,
        main_cue_ms: None,
        hot_cues: Vec::new(),
        loop_region: None,
        analysis_status: "empty".into(),
        waveform: WaveformView {
            peaks: Vec::new(),
            beat_grid: Vec::new(),
        },
    }
}

fn phase_of(session: &LiveSession) -> PhaseView {
    let (Some(bpm_a), Some(bpm_b)) = (session.decks[0].snap.bpm, session.decks[1].snap.bpm) else {
        return PhaseView {
            error_beats: 0.0,
            lead: "aligned".into(),
        };
    };
    let err = phase_error(
        beat_phase(
            session.decks[0].snap.position_ms,
            bpm_a * session.decks[0].snap.speed,
        ),
        beat_phase(
            session.decks[1].snap.position_ms,
            bpm_b * session.decks[1].snap.speed,
        ),
    );
    let lead = if err > 0.02 {
        "B"
    } else if err < -0.02 {
        "A"
    } else {
        "aligned"
    };
    PhaseView {
        error_beats: err,
        lead: lead.into(),
    }
}

fn waveform_event(snap: &DeckSnap, analysis: &Analysis) -> Value {
    json!({
        "fileId": snap.file_id,
        "peaks": analysis.peaks,
        "resolutions": analysis.resolutions,
        "beatGrid": analysis.beat_grid,
        "bpm": analysis.bpm,
        "key": analysis.key,
    })
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PersistedSession {
    id: String,
    status: String,
    preserved: bool,
    workbench: String,
    primary: DeckId,
    teach_step: u8,
    steps_completed: u8,
    sync_hand_practiced: bool,
    cue_mix: f32,
    master_gain: f32,
    cue_gain: f32,
    crossfader: f32,
    decks: [DeckSnap; 2],
    created_at: i64,
    updated_at: i64,
}

fn persist_of(session: &LiveSession) -> PersistedSession {
    PersistedSession {
        id: session.id.clone(),
        status: session.status.clone(),
        preserved: session.preserved,
        workbench: session.workbench.clone(),
        primary: session.primary,
        teach_step: session.teach_step,
        steps_completed: session.steps_completed,
        sync_hand_practiced: session.sync_hand_practiced,
        cue_mix: session.cue_mix,
        master_gain: session.master_gain,
        cue_gain: session.cue_gain,
        crossfader: session.crossfader,
        decks: [session.decks[0].snap.clone(), session.decks[1].snap.clone()],
        created_at: session.created_at,
        updated_at: session.updated_at,
    }
}

async fn save_session(store: &Store, session: &LiveSession) -> Result<(), EngineError> {
    let mut persisted = persist_of(session);
    persisted.updated_at = now_ms();
    let body =
        serde_json::to_string(&persisted).map_err(|err| EngineError::storage(err.to_string()))?;
    store
        .save_session(
            &persisted.id,
            &persisted.status,
            &body,
            persisted.updated_at,
        )
        .await
}

async fn rehydrate(store: &Store, raw: PersistedSession) -> Result<LiveSession, EngineError> {
    let mut decks = [LiveDeck::empty(), LiveDeck::empty()];
    for (index, snap) in raw.decks.into_iter().enumerate() {
        let (pcm, analysis) = if let Some(path) = snap.path.clone() {
            let decoded = decode_file(Path::new(&path)).ok().map(Arc::new);
            let analysis = if let Some(hash) = &snap.content_hash {
                if let Some(body) = store.get_analysis(hash).await? {
                    serde_json::from_str(&body).ok()
                } else {
                    None
                }
            } else {
                None
            };
            (decoded, analysis)
        } else {
            (None, None)
        };
        decks[index] = LiveDeck::from_snap(snap, pcm, analysis);
    }
    Ok(LiveSession {
        id: raw.id,
        status: raw.status,
        preserved: raw.preserved,
        workbench: raw.workbench,
        primary: raw.primary,
        teach_step: raw.teach_step,
        steps_completed: raw.steps_completed,
        sync_hand_practiced: raw.sync_hand_practiced,
        cue_mix: raw.cue_mix,
        master_gain: raw.master_gain,
        cue_gain: raw.cue_gain,
        crossfader: raw.crossfader,
        decks,
        created_at: raw.created_at,
        updated_at: raw.updated_at,
    })
}

async fn read_library_asset(db: &Path, file_id: &str) -> Result<Option<AssetRecord>, EngineError> {
    if !db.is_file() {
        return Ok(None);
    }
    let options = SqliteConnectOptions::new()
        .filename(db)
        .read_only(true)
        .busy_timeout(Duration::from_secs(2));
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await
        .map_err(|err| EngineError::storage(format!("读文件库失败：{err}")))?;
    let queried = sqlx::query(
        "SELECT file_path, filename, title, artist, format, file_exists
         FROM assets WHERE id = ?1",
    )
    .bind(file_id)
    .fetch_optional(&pool)
    .await;
    pool.close().await;
    let row = match queried {
        Ok(row) => row,
        Err(err) if err.to_string().contains("no such table") => return Ok(None),
        Err(err) => return Err(EngineError::storage(format!("读文件库失败：{err}"))),
    };
    let Some(row) = row else {
        return Ok(None);
    };
    let path: String = row.try_get(0).unwrap_or_default();
    let filename: String = row.try_get(1).unwrap_or_default();
    let title: Option<String> = row.try_get(2).unwrap_or(None);
    let artist: Option<String> = row.try_get(3).unwrap_or(None);
    let format: String = row.try_get(4).unwrap_or_else(|_| "wav".into());
    let exists: i64 = row.try_get(5).unwrap_or(0);
    let path = {
        let trimmed = path.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    };
    let stream = path.as_deref().is_some_and(is_stream_token);
    let present = exists != 0 && path.is_some() && !stream;
    let title = title
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| {
            if filename.trim().is_empty() {
                file_id.to_string()
            } else {
                filename
            }
        });
    Ok(Some(AssetRecord {
        file_id: file_id.to_string(),
        path,
        title,
        artist: artist.unwrap_or_default(),
        source_kind: if stream {
            "stream".into()
        } else {
            "file".into()
        },
        is_placeholder: !present,
        engine_usable: present,
        container: if format.trim().is_empty() {
            "wav".into()
        } else {
            format
        },
        bpm: None,
        musical_key: None,
        recording_id: None,
    }))
}

async fn load_assets(store: &Store) -> Result<HashMap<String, AssetRecord>, EngineError> {
    let mut map = HashMap::new();
    for (id, body) in store.list_assets().await? {
        if let Ok(asset) = serde_json::from_str::<AssetRecord>(&body) {
            map.insert(id, asset);
        }
    }
    Ok(map)
}

fn pause_all(session: &mut LiveSession) -> Vec<Value> {
    let mut events = Vec::new();
    for deck in &mut session.decks {
        if deck.snap.transport_playing {
            deck.sync_pos();
            deck.snap.transport_playing = false;
            events.push(scrobble_json(deck, Some(now_iso())));
        }
    }
    events
}

fn end_plays(session: &mut LiveSession) -> Vec<Value> {
    pause_all(session)
}

fn end_deck(deck: &mut LiveDeck) -> Vec<Value> {
    if deck.snap.transport_playing || deck.snap.play_session_id.is_some() {
        deck.sync_pos();
        deck.snap.transport_playing = false;
        let event = scrobble_json(deck, Some(now_iso()));
        deck.snap.play_session_id = None;
        vec![event]
    } else {
        Vec::new()
    }
}

fn scrobble_json(deck: &LiveDeck, ended_at: Option<String>) -> Value {
    json!({
        "fileId": deck.snap.file_id,
        "playSessionId": deck.snap.play_session_id.clone().unwrap_or_else(|| new_id("play")),
        "startedAt": deck.snap.play_started_at.clone().unwrap_or_else(now_iso),
        "endedAt": ended_at,
        "heardMs": deck.snap.heard_ms,
        "durationMs": deck.snap.duration_ms.round() as i64,
        "engine": "file_engine",
        "title": deck.snap.title,
        "artist": deck.snap.artist,
    })
}

fn reject_stream_token(value: &str) -> Result<(), EngineError> {
    if is_stream_token(value) {
        Err(EngineError::stream_rejected())
    } else {
        Ok(())
    }
}

fn uuid_or_null(value: &str) -> Value {
    if uuid::Uuid::parse_str(value).is_ok() {
        json!(value)
    } else {
        Value::Null
    }
}

fn new_id(prefix: &str) -> String {
    format!("{prefix}_{}", uuid::Uuid::new_v4())
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn now_iso() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn ms_to_samples(ms: f64) -> f64 {
    ms * SAMPLE_RATE as f64 / 1000.0
}

fn samples_to_ms(samples: f64) -> f64 {
    samples * 1000.0 / SAMPLE_RATE as f64
}

const PARTNER_TIMEOUT: Duration = Duration::from_millis(500);
/// Core's hand-off stops official playback via ncm-cli, whose control calls wait up to 30s.
const CORE_HANDOFF_TIMEOUT: Duration = Duration::from_secs(35);
const CORE_LAYER_TIMEOUT: Duration = Duration::from_secs(2);

async fn fetch_stats(base: &str, file_id: &str) -> Result<Value, String> {
    let path = format!("/v1/listen/stats?fileId={}", url_encode(file_id));
    let body = request_http("GET", base, &path, None, PARTNER_TIMEOUT).await?;
    serde_json::from_str(&body).map_err(|err| err.to_string())
}

/// The desktop client already asks core to enter the file layer before it asks
/// this engine to load. Repeating that hand-off runs `ncm-cli stop` again. If
/// core is already on the file layer, skip it. Otherwise wait long enough for
/// the stop to finish so the two layers cannot stack.
async fn notify_core_file_layer(base: &str, body: &Value) -> Result<(), EngineError> {
    if core_already_on_file_layer(base).await {
        return Ok(());
    }
    post_json_timeout(
        base,
        "/v1/playback/hand-off/to-file",
        body,
        CORE_HANDOFF_TIMEOUT,
    )
    .await
}

async fn core_already_on_file_layer(base: &str) -> bool {
    let Ok(body) = request_http("GET", base, "/v1/playback/layer", None, CORE_LAYER_TIMEOUT).await
    else {
        return false;
    };
    response_layer_is_file(&body)
}

fn response_layer_is_file(body: &str) -> bool {
    let Ok(value) = serde_json::from_str::<Value>(body) else {
        return false;
    };
    value
        .get("data")
        .and_then(|data| data.get("activeLayer"))
        .and_then(|layer| layer.as_str())
        .is_some_and(|layer| layer.eq_ignore_ascii_case("file"))
}

async fn post_json(base: &str, path: &str, body: &Value) -> Result<(), EngineError> {
    post_json_timeout(base, path, body, PARTNER_TIMEOUT).await
}

async fn post_json_timeout(
    base: &str,
    path: &str,
    body: &Value,
    timeout: Duration,
) -> Result<(), EngineError> {
    request_http("POST", base, path, Some(&body.to_string()), timeout)
        .await
        .map(|_| ())
        .map_err(|message| {
            if message.contains("STREAM_NOT_ALLOWED") {
                EngineError::stream_rejected()
            } else {
                EngineError::handoff_failed(message)
            }
        })
}

async fn post_raw(base: &str, path: &str, body: &str) -> Result<String, String> {
    request_http("POST", base, path, Some(body), PARTNER_TIMEOUT).await
}

async fn request_http(
    method: &str,
    base: &str,
    path: &str,
    body: Option<&str>,
    timeout: Duration,
) -> Result<String, String> {
    let base = base.trim_end_matches('/');
    let url = format!("{base}{path}");
    let rest = url
        .strip_prefix("http://")
        .ok_or_else(|| "only http:// is used for local partners".to_string())?;
    let (hostport, _) = match rest.split_once('/') {
        Some((host, _)) => (host.to_string(), ()),
        None => (rest.to_string(), ()),
    };
    let (host, port) = if let Some((host, port)) = hostport.rsplit_once(':') {
        (
            host.to_string(),
            port.parse::<u16>().map_err(|e| e.to_string())?,
        )
    } else {
        (hostport.clone(), 80)
    };
    let connect = tokio::net::TcpStream::connect((host.as_str(), port));
    let mut stream = tokio::time::timeout(timeout, connect)
        .await
        .map_err(|_| "本地服务没有在时限内回应".to_string())?
        .map_err(|err| err.to_string())?;
    let body = body.unwrap_or("");
    let request = format!(
        "{method} {path} HTTP/1.1\r\nHost: {hostport}\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    stream
        .write_all(request.as_bytes())
        .await
        .map_err(|err| err.to_string())?;
    let mut buf = Vec::new();
    let _ = tokio::time::timeout(timeout, stream.read_to_end(&mut buf))
        .await
        .map_err(|_| "本地服务没有在时限内回应".to_string())?
        .map_err(|err| err.to_string())?;
    let text = String::from_utf8_lossy(&buf).to_string();
    let (head, resp) = text.split_once("\r\n\r\n").unwrap_or(("", text.as_str()));
    let status_ok = head
        .split_whitespace()
        .nth(1)
        .map(|code| code.starts_with('2'))
        .unwrap_or(false);
    if !status_ok {
        return Err(format!("{head}\n{resp}"));
    }
    Ok(resp.to_string())
}

fn url_encode(value: &str) -> String {
    let mut out = String::new();
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Split request is stored on the engine so the route follows the device profile.
pub async fn set_devices(engine: &FileEngine, devices: DeviceProfile, split: Option<bool>) {
    {
        let mut live = engine.live.lock().await;
        live.devices = devices;
        live.split_request = split;
        let channels = route_channels(&live) as u16;
        if live.output_channels != channels {
            live.output_attempted = false;
        }
    }
    engine.align_output().await;
}

pub async fn route_name(engine: &FileEngine) -> (String, bool, bool) {
    let live = engine.live.lock().await;
    let (route, enabled, locked) = route_of(&live);
    (route.as_str().into(), enabled, locked)
}
