//! Contract tests for the file dual-deck engine.

use aloud_file_engine::{
    serve_on, set_devices, write_wav_mono, AssetRecord, AudioPreference, ControlOp, CreateSession,
    DeckId, DeviceProfile, EngineOptions, FileEngine, HandoffFile, HandoffOfficial, BUFFER_FRAMES,
    PARTNER_NEEDS_FILE, SAMPLE_RATE, SPLIT_NOTE, STREAM_NOT_ALLOWED,
};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tempfile::TempDir;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn sine(path: &Path, hz: f32) {
    let n = SAMPLE_RATE as usize * 2;
    let mut samples = vec![0.0f32; n];
    for (index, sample) in samples.iter_mut().enumerate() {
        let t = index as f32 / SAMPLE_RATE as f32;
        *sample = 0.4 * (2.0 * std::f32::consts::PI * hz * t).sin();
    }
    write_wav_mono(path, SAMPLE_RATE, &samples).unwrap();
}

fn channel_rms(interleaved: &[f32], channel: usize, channels: usize) -> f32 {
    let mut acc = 0.0f64;
    let mut count = 0usize;
    for frame in interleaved.chunks(channels) {
        if let Some(sample) = frame.get(channel) {
            let sample = *sample as f64;
            acc += sample * sample;
            count += 1;
        }
    }
    if count == 0 {
        0.0
    } else {
        (acc / count as f64).sqrt() as f32
    }
}

fn channel_peak(interleaved: &[f32], channel: usize, channels: usize) -> f32 {
    interleaved
        .chunks(channels)
        .filter_map(|frame| frame.get(channel).copied())
        .map(f32::abs)
        .fold(0.0f32, f32::max)
}

fn click(path: &Path, bpm: f32) {
    let sr = SAMPLE_RATE;
    let n = sr as usize * 4;
    let mut samples = vec![0.0f32; n];
    let interval = sr as f64 * 60.0 / bpm as f64;
    let mut at = 0.0f64;
    while at < n as f64 {
        let start = at as usize;
        for k in 0..140 {
            if start + k < n {
                let env = 1.0 - k as f32 / 140.0;
                let t = k as f32 / sr as f32;
                samples[start + k] += env * (2.0 * std::f32::consts::PI * 1_000.0 * t).sin();
            }
        }
        at += interval;
    }
    write_wav_mono(path, sr, &samples).unwrap();
}

fn asset(id: &str, path: &Path) -> AssetRecord {
    AssetRecord {
        file_id: id.to_string(),
        path: Some(path.display().to_string()),
        title: id.to_string(),
        artist: "Local".into(),
        source_kind: "file".into(),
        is_placeholder: false,
        engine_usable: true,
        container: "wav".into(),
        bpm: Some(120.0),
        musical_key: Some("8A".into()),
        recording_id: None,
    }
}

async fn open(dir: &Path) -> Arc<FileEngine> {
    FileEngine::open(&dir.join("engine.sqlite"), EngineOptions::default())
        .await
        .unwrap()
}

async fn load_two(dir: &Path) -> (Arc<FileEngine>, String, String) {
    let engine = open(dir).await;
    let a = dir.join("a.wav");
    let b = dir.join("b.wav");
    click(&a, 120.0);
    click(&b, 120.0);
    engine.register_asset(asset("file-a", &a)).await.unwrap();
    engine.register_asset(asset("file-b", &b)).await.unwrap();
    (engine, "file-a".into(), "file-b".into())
}

#[tokio::test]
async fn stream_is_rejected_and_does_not_start_the_engine() {
    let dir = TempDir::new().unwrap();
    let engine = open(dir.path()).await;
    for token in [
        "https://music.163.com/song/media",
        "stream:abc",
        "netease:12345",
        "official:9",
    ] {
        let err = engine
            .handoff_to_file(HandoffFile {
                file_id: Some(token.into()),
                ..HandoffFile::default()
            })
            .await
            .unwrap_err();
        assert_eq!(err.code, STREAM_NOT_ALLOWED, "{token}");
    }
    let err = engine
        .handoff_to_file(HandoffFile {
            file_id: Some("file-a".into()),
            url: Some("http://example.test/audio".into()),
            ..HandoffFile::default()
        })
        .await
        .unwrap_err();
    assert_eq!(err.code, STREAM_NOT_ALLOWED);
    engine
        .register_asset(AssetRecord {
            file_id: "stream-neighbor".into(),
            path: None,
            title: "Stream only".into(),
            artist: "NetEase".into(),
            source_kind: "stream".into(),
            is_placeholder: false,
            engine_usable: false,
            container: "stream".into(),
            bpm: Some(120.0),
            musical_key: Some("8A".into()),
            recording_id: None,
        })
        .await
        .unwrap();
    let err = engine
        .handoff_to_file(HandoffFile {
            file_id: Some("stream-neighbor".into()),
            deck: Some(DeckId::A),
            ..HandoffFile::default()
        })
        .await
        .unwrap_err();
    assert_eq!(err.code, STREAM_NOT_ALLOWED);
    let state = engine.state().await;
    assert_eq!(state.layer, "idle");
    assert!(!state.engine_running);
    assert!(!state.audio_device_open);
    assert!(!state.file_sounding);
    assert!(engine.exclusivity_ok().await);
    let idle = engine
        .create_session(CreateSession {
            stream_only: true,
            ..CreateSession::default()
        })
        .await
        .unwrap();
    assert!(!idle.started);
    assert!(!idle.engine_running);
    assert_eq!(idle.workbench, "stream_only");
}

#[tokio::test]
async fn one_file_is_single_deck_and_two_files_open_the_mixer() {
    let dir = TempDir::new().unwrap();
    let (engine, a, b) = load_two(dir.path()).await;
    let empty = engine
        .create_session(CreateSession {
            empty_library: true,
            ..CreateSession::default()
        })
        .await
        .unwrap();
    assert!(!empty.started);
    assert_eq!(empty.workbench, "empty");
    assert!(!empty.audio_device_open);

    let one = engine
        .create_session(CreateSession {
            file_ids: vec![a.clone()],
            primary_deck: DeckId::A,
            ..CreateSession::default()
        })
        .await
        .unwrap();
    assert!(one.engine_running);
    assert!(!one.dual_deck);
    assert!(!one.mixer_active);
    assert!(!one.dual_waveform);
    assert!(!one.teach_enabled);
    assert_eq!(one.decks.a.file_id.as_deref(), Some(a.as_str()));
    assert!(one.decks.b.file_id.is_none());
    assert!(one.decks.a.waveform.peaks.iter().all(|v| v.is_finite()));
    assert!(!one.decks.a.waveform.beat_grid.is_empty());
    let err = engine
        .control(ControlOp::Crossfader { value: 0.2 })
        .await
        .unwrap_err();
    assert_eq!(err.code, "ENGINE_CONFLICT");
    let err = engine
        .teach_step(one.session_id.as_deref().unwrap(), 1)
        .await
        .unwrap_err();
    assert_eq!(err.code, "ENGINE_CONFLICT");
    engine
        .control(ControlOp::Play { deck: DeckId::A })
        .await
        .unwrap();
    assert!(engine.state().await.file_sounding);
    assert!(engine.exclusivity_ok().await);

    let dual = engine
        .create_session(CreateSession {
            file_ids: vec![a, b],
            ..CreateSession::default()
        })
        .await
        .unwrap();
    assert!(dual.dual_deck && dual.mixer_active && dual.teach_enabled && dual.dual_waveform);
    assert!(dual.decks.a.file_id.is_some() && dual.decks.b.file_id.is_some());
    engine
        .control(ControlOp::Crossfader { value: 1.0 })
        .await
        .unwrap();
    assert!((engine.state().await.crossfader - 1.0).abs() < 1e-4);
}

#[tokio::test]
async fn preserve_and_resume_survive_restart() {
    let dir = TempDir::new().unwrap();
    let db = dir.path().join("engine.sqlite");
    let a = dir.path().join("a.wav");
    let b = dir.path().join("b.wav");
    click(&a, 120.0);
    click(&b, 120.0);
    // Keep the saved playhead still. A live output device would move it
    // between play and preserve.
    let opts = EngineOptions {
        audio: AudioPreference::Null,
        ..EngineOptions::default()
    };
    let engine = FileEngine::open(&db, opts).await.unwrap();
    engine.register_asset(asset("file-a", &a)).await.unwrap();
    engine.register_asset(asset("file-b", &b)).await.unwrap();
    let created = engine
        .create_session(CreateSession {
            file_ids: vec!["file-a".into(), "file-b".into()],
            ..CreateSession::default()
        })
        .await
        .unwrap();
    let id = created.session_id.clone().unwrap();
    engine
        .control(ControlOp::Seek {
            deck: DeckId::A,
            position_ms: 1_500.0,
        })
        .await
        .unwrap();
    engine
        .control(ControlOp::Quantize {
            deck: DeckId::A,
            enabled: false,
        })
        .await
        .unwrap();
    engine
        .control(ControlOp::HotCue {
            deck: DeckId::A,
            index: 3,
            action: "set".into(),
        })
        .await
        .unwrap();
    engine
        .control(ControlOp::Fader {
            deck: DeckId::B,
            value: 0.25,
        })
        .await
        .unwrap();
    engine
        .control(ControlOp::Play { deck: DeckId::A })
        .await
        .unwrap();
    let preserved = engine.preserve(&id).await.unwrap();
    assert!(preserved.preserved);
    assert!(!preserved.file_sounding);
    assert!(!preserved.official_sounding);
    assert_eq!(preserved.decks.a.file_id.as_deref(), Some("file-a"));
    assert_eq!(preserved.decks.b.file_id.as_deref(), Some("file-b"));
    assert!((preserved.decks.b.fader - 0.25).abs() < 1e-4);
    assert!(preserved.decks.a.hot_cues.iter().any(|cue| cue.index == 3));
    engine.shutdown().await;
    drop(engine);

    let engine = FileEngine::open(&db, EngineOptions::default())
        .await
        .unwrap();
    let current = engine.current_session().await.unwrap().unwrap();
    assert!(current.preserved);
    assert_eq!(current.session_id.as_deref(), Some(id.as_str()));
    assert_eq!(current.decks.a.file_id.as_deref(), Some("file-a"));
    assert_eq!(current.decks.b.file_id.as_deref(), Some("file-b"));
    assert!((current.decks.b.fader - 0.25).abs() < 1e-4);
    assert!(current.decks.a.hot_cues.iter().any(|cue| cue.index == 3));
    assert!((current.decks.a.position_ms - 1_500.0).abs() < 30.0);
    assert!(!current.audio_device_open);
    let resumed = engine.resume(&id).await.unwrap();
    assert!(!resumed.preserved);
    assert_eq!(resumed.layer, "file");
    assert!(resumed.file_accepts_transport);
    assert!(!resumed.official_accepts_transport);
    assert_eq!(resumed.decks.a.file_id.as_deref(), Some("file-a"));
    assert_eq!(resumed.decks.b.file_id.as_deref(), Some("file-b"));
    assert!(resumed.decks.a.playing);
    assert!(engine.exclusivity_ok().await);
}

#[tokio::test]
async fn handoff_never_lets_both_layers_sound_or_accept_transport() {
    let dir = TempDir::new().unwrap();
    let (engine, a, _) = load_two(dir.path()).await;
    let created = engine
        .create_session(CreateSession {
            file_ids: vec![a.clone()],
            ..CreateSession::default()
        })
        .await
        .unwrap();
    let id = created.session_id.clone().unwrap();
    engine
        .control(ControlOp::Play { deck: DeckId::A })
        .await
        .unwrap();
    assert!(engine.state().await.file_sounding);
    assert!(engine.exclusivity_ok().await);

    let denied = engine
        .handoff_to_official(HandoffOfficial {
            session_id: Some(id.clone()),
            recording_id: Some("netease:1".into()),
            preview: Some(false),
            ..HandoffOfficial::default()
        })
        .await
        .unwrap_err();
    assert_eq!(denied.code, "ENGINE_HANDOFF_FAILED");
    assert_eq!(engine.state().await.layer, "file");

    let official = engine
        .handoff_to_official(HandoffOfficial {
            session_id: Some(id.clone()),
            recording_id: Some("netease:1".into()),
            encrypted_id: Some("enc".into()),
            original_id: Some("1".into()),
            preview: Some(true),
            ..HandoffOfficial::default()
        })
        .await
        .unwrap();
    assert_eq!(official.layer, "official");
    assert!(official.official_sounding && official.official_accepts_transport);
    assert!(!official.file_sounding && !official.file_accepts_transport);
    assert!(official.preserved);
    assert_eq!(official.decks.a.file_id.as_deref(), Some(a.as_str()));
    assert!(engine.exclusivity_ok().await);
    let blocked = engine
        .control(ControlOp::Play { deck: DeckId::A })
        .await
        .unwrap_err();
    assert_eq!(blocked.code, "ENGINE_CONFLICT");

    let rejected = engine
        .handoff_to_file(HandoffFile {
            file_id: Some("https://stream.example/track".into()),
            deck: Some(DeckId::B),
            session_id: Some(id.clone()),
            ..HandoffFile::default()
        })
        .await
        .unwrap_err();
    assert_eq!(rejected.code, STREAM_NOT_ALLOWED);
    let still = engine.state().await;
    assert_eq!(still.layer, "official");
    assert!(still.official_sounding && !still.file_sounding);
    assert!(engine.exclusivity_ok().await);

    let back = engine
        .handoff_to_file(HandoffFile {
            file_id: Some(a.clone()),
            deck: Some(DeckId::A),
            session_id: Some(id),
            ..HandoffFile::default()
        })
        .await
        .unwrap();
    assert_eq!(back.layer, "file");
    assert!(back.file_accepts_transport && !back.official_accepts_transport);
    assert!(!back.official_sounding);
    assert_eq!(back.decks.a.file_id.as_deref(), Some(a.as_str()));
    assert!(engine.exclusivity_ok().await);
}

#[tokio::test]
async fn device_profile_picks_split_or_phones() {
    let dir = TempDir::new().unwrap();
    let engine = open(dir.path()).await;
    let state = engine.state().await;
    assert_eq!(state.route, "split-lr");
    assert!(state.split_locked && state.split_enabled);
    assert_eq!(state.split_note, SPLIT_NOTE);
    assert!((state.cue_gain_db - 3.0).abs() < 0.05);
    assert_eq!(state.buffer_ms, 10);
    set_devices(
        &engine,
        DeviceProfile {
            output_count: 2,
            max_channels: 2,
        },
        None,
    )
    .await;
    let phones = engine.state().await;
    assert_eq!(phones.route, "main-and-phones");
    assert!(!phones.split_locked);
    engine
        .control(ControlOp::Split { enabled: true })
        .await
        .unwrap_err();
    set_devices(
        &engine,
        DeviceProfile {
            output_count: 1,
            max_channels: 2,
        },
        Some(false),
    )
    .await;
    let locked = engine.state().await;
    assert_eq!(locked.route, "split-lr");
    assert!(locked.split_locked);
}

#[tokio::test]
async fn sessions_recipes_recordings_and_progress_persist() {
    let dir = TempDir::new().unwrap();
    let db = dir.path().join("engine.sqlite");
    let header = {
        let engine = FileEngine::open(&db, EngineOptions::default())
            .await
            .unwrap();
        let a = dir.path().join("a.wav");
        let b = dir.path().join("b.wav");
        click(&a, 120.0);
        click(&b, 118.0);
        engine.register_asset(asset("file-a", &a)).await.unwrap();
        engine.register_asset(asset("file-b", &b)).await.unwrap();
        let created = engine
            .create_session(CreateSession {
                file_ids: vec!["file-a".into(), "file-b".into()],
                ..CreateSession::default()
            })
            .await
            .unwrap();
        let id = created.session_id.clone().unwrap();
        engine
            .control(ControlOp::Sync {
                deck: DeckId::B,
                enabled: true,
            })
            .await
            .unwrap();
        let demo = engine.teach_step(&id, 2).await.unwrap();
        assert_eq!(demo["syncHandPracticed"], false);
        engine
            .control(ControlOp::Sync {
                deck: DeckId::B,
                enabled: false,
            })
            .await
            .unwrap();
        for step in 1..=4 {
            engine.teach_step(&id, step).await.unwrap();
        }
        let progress = engine.progress().await;
        assert!(progress.sync_hand_practiced);
        assert_eq!(progress.teach_steps_completed & 0b1111, 0b1111);
        engine
            .save_recipe(
                Some(id.clone()),
                Some("过渡".into()),
                json!([{ "op": "hotcue", "deck": "A", "index": 1, "positionMs": 800.0 }]),
            )
            .await
            .unwrap();
        let single = engine.recording("start", &id).await.unwrap();
        assert_eq!(single["status"], "recording");
        engine
            .control(ControlOp::Play { deck: DeckId::A })
            .await
            .unwrap();
        engine
            .control(ControlOp::Play { deck: DeckId::B })
            .await
            .unwrap();
        let _ = engine.render(2_000).await;
        let stopped = engine.recording("stop", &id).await.unwrap();
        assert_eq!(stopped["status"], "ready");
        let path = PathBuf::from(stopped["path"].as_str().unwrap());
        let bytes = std::fs::read(&path).unwrap();
        assert!(bytes.starts_with(b"RIFF"));
        assert!(bytes.len() > 100);
        engine.end_session(&id).await.unwrap();
        let err = engine.recording("start", &id).await.unwrap_err();
        assert_eq!(err.code, "ENGINE_CONFLICT");
        engine.shutdown().await;
        std::fs::read(&db).unwrap()
    };
    assert!(header.starts_with(b"SQLite format 3"));
    std::fs::remove_file(dir.path().join("a.wav")).unwrap();
    let engine = FileEngine::open(&db, EngineOptions::default())
        .await
        .unwrap();
    assert!(engine.current_session().await.unwrap().is_none());
    let recipes = engine.list_recipes().await.unwrap();
    assert_eq!(recipes.len(), 1);
    assert_eq!(recipes[0]["name"], "过渡");
    let recordings = engine.list_recordings().await.unwrap();
    assert_eq!(recordings.len(), 1);
    assert_eq!(recordings[0]["status"], "ready");
    let progress = engine.progress().await;
    assert!(progress.sync_hand_practiced);
    assert_eq!(progress.teach_steps_completed & 0b1111, 0b1111);
}

#[tokio::test]
async fn partners_label_streams_and_stems_do_not_unload() {
    let dir = TempDir::new().unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let mut buf = vec![0u8; 2048];
            let _ = socket.read(&mut buf).await;
            let text = String::from_utf8_lossy(&buf);
            let body = if text.contains("fileId=file-b") {
                r#"{"workId":"w","fileId":"file-b","listenCount":4,"lastHeardAt":"2026-11-02T10:00:00+08:00"}"#
            } else {
                r#"{"workId":null,"fileId":"x","listenCount":0,"lastHeardAt":null}"#
            };
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            let _ = socket.write_all(resp.as_bytes()).await;
        }
    });
    let mut opts = EngineOptions::default();
    opts.nolan_base = Some(format!("http://127.0.0.1:{port}"));
    let engine = FileEngine::open(&dir.path().join("engine.sqlite"), opts)
        .await
        .unwrap();
    let a = dir.path().join("a.wav");
    let b = dir.path().join("b.wav");
    let c = dir.path().join("c.wav");
    click(&a, 120.0);
    click(&b, 122.0);
    click(&c, 140.0);
    engine.register_asset(asset("file-a", &a)).await.unwrap();
    let mut b_asset = asset("file-b", &b);
    b_asset.bpm = Some(122.0);
    b_asset.musical_key = Some("8B".into());
    engine.register_asset(b_asset).await.unwrap();
    let mut c_asset = asset("file-c", &c);
    c_asset.bpm = Some(90.0);
    c_asset.musical_key = Some("1A".into());
    engine.register_asset(c_asset).await.unwrap();
    engine
        .register_asset(AssetRecord {
            file_id: "stream-b".into(),
            path: None,
            title: "Only stream".into(),
            artist: "Cloud".into(),
            source_kind: "stream".into(),
            is_placeholder: false,
            engine_usable: false,
            container: "stream".into(),
            bpm: Some(121.0),
            musical_key: Some("8A".into()),
            recording_id: None,
        })
        .await
        .unwrap();
    let partners = engine.partners("file-a").await.unwrap();
    assert!((2..=3).contains(&partners.len()), "{partners:?}");
    assert!(partners
        .iter()
        .any(|p| p.file_id == "file-b" && p.can_load_to_deck));
    let stream_only = {
        let dir = TempDir::new().unwrap();
        let engine = open(dir.path()).await;
        let a = dir.path().join("a.wav");
        click(&a, 120.0);
        engine.register_asset(asset("file-a", &a)).await.unwrap();
        engine
            .register_asset(AssetRecord {
                file_id: "only-stream".into(),
                path: None,
                title: "Stream".into(),
                artist: "Cloud".into(),
                source_kind: "stream".into(),
                is_placeholder: false,
                engine_usable: false,
                container: "stream".into(),
                bpm: Some(120.0),
                musical_key: Some("8A".into()),
                recording_id: None,
            })
            .await
            .unwrap();
        engine.partners("file-a").await.unwrap()
    };
    assert_eq!(stream_only.len(), 1);
    assert!(!stream_only[0].can_load_to_deck);
    assert_eq!(
        stream_only[0].blocked_label.as_deref(),
        Some(PARTNER_NEEDS_FILE)
    );

    let created = engine
        .create_session(CreateSession {
            file_ids: vec!["file-a".into(), "file-b".into()],
            ..CreateSession::default()
        })
        .await
        .unwrap();
    let before = (
        created.decks.a.file_id.clone(),
        created.decks.b.file_id.clone(),
    );
    let err = engine.request_stems("file-a").await.unwrap_err();
    assert_eq!(err.code, "STEMS_UNAVAILABLE");
    assert!(err.message.contains("分轨没做成"));
    let after = engine.state().await;
    assert_eq!(after.decks.a.file_id, before.0);
    assert_eq!(after.decks.b.file_id, before.1);

    let rows_before = engine.analysis_rows().await.unwrap();
    let first = engine.analysis("file-c").await.unwrap();
    assert_eq!(first["fromCache"], false);
    assert!(first["peaks"]
        .as_array()
        .unwrap()
        .iter()
        .all(|v| v.is_number()));
    assert!(first.get("image").is_none());
    let second = engine.analysis("file-c").await.unwrap();
    assert_eq!(second["fromCache"], true);
    assert_eq!(engine.analysis_rows().await.unwrap(), rows_before + 1);

    let bad = dir.path().join("notes.txt");
    std::fs::write(&bad, b"not audio").unwrap();
    engine
        .register_asset(AssetRecord {
            file_id: "bad".into(),
            path: Some(bad.display().to_string()),
            title: "bad".into(),
            artist: "x".into(),
            source_kind: "file".into(),
            is_placeholder: false,
            engine_usable: true,
            container: "txt".into(),
            bpm: None,
            musical_key: None,
            recording_id: None,
        })
        .await
        .unwrap();
    let err = engine
        .handoff_to_file(HandoffFile {
            file_id: Some("bad".into()),
            ..HandoffFile::default()
        })
        .await
        .unwrap_err();
    assert_eq!(err.code, "FORMAT_UNSUPPORTED");
    assert!(engine.state().await.dual_deck);
}

#[tokio::test]
async fn scrobble_failure_does_not_stop_playback() {
    let dir = TempDir::new().unwrap();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let mut buf = vec![0u8; 4096];
            let _ = socket.read(&mut buf).await;
            let text = String::from_utf8_lossy(&buf);
            assert!(text.contains("\"engine\":\"file_engine\"") || text.contains("engine"));
            let resp = "HTTP/1.1 500 ERR\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            let _ = socket.write_all(resp.as_bytes()).await;
        }
    });
    let mut opts = EngineOptions::default();
    opts.nolan_base = Some(format!("http://127.0.0.1:{port}"));
    let a = dir.path().join("a.wav");
    click(&a, 120.0);
    let engine = FileEngine::open(&dir.path().join("engine.sqlite"), opts)
        .await
        .unwrap();
    engine.register_asset(asset("file-a", &a)).await.unwrap();
    engine
        .create_session(CreateSession {
            file_ids: vec!["file-a".into()],
            ..CreateSession::default()
        })
        .await
        .unwrap();
    engine
        .control(ControlOp::Play { deck: DeckId::A })
        .await
        .unwrap();
    let _ = engine.render(SAMPLE_RATE as usize / 10).await;
    engine
        .control(ControlOp::Pause { deck: DeckId::A })
        .await
        .unwrap();
    assert!(engine.state().await.layer == "file");
    assert!(engine.pending_scrobble_count().await.unwrap() >= 1);
}

#[tokio::test]
async fn http_rejects_streams_and_websocket_pushes_peaks() {
    let dir = TempDir::new().unwrap();
    let a = dir.path().join("a.wav");
    click(&a, 120.0);
    let engine = open(dir.path()).await;
    engine.register_asset(asset("file-a", &a)).await.unwrap();
    let addr = serve_on(engine.clone(), "127.0.0.1:0").await.unwrap();
    let reject = http(
        &addr,
        "POST",
        "/v1/playback/hand-off/to-file",
        Some(r#"{"fileId":"https://music.163.com/song"}"#),
    )
    .await;
    assert_eq!(reject.0, 409);
    assert!(reject.1.contains(STREAM_NOT_ALLOWED));

    let mut socket = tokio::net::TcpStream::connect(addr).await.unwrap();
    let upgrade = format!(
        "GET /v1/ws HTTP/1.1\r\nHost: {addr}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n"
    );
    socket.write_all(upgrade.as_bytes()).await.unwrap();
    let mut buf = vec![0u8; 2048];
    let n = socket.read(&mut buf).await.unwrap();
    let head = String::from_utf8_lossy(&buf[..n]);
    assert!(head.contains("101"), "{head}");
    http(
        &addr,
        "POST",
        "/v1/practice/sessions",
        Some(r#"{"fileIds":["file-a"],"primaryDeck":"A"}"#),
    )
    .await;
    let mut collected = head.as_bytes().to_vec();
    for _ in 0..8 {
        let mut frame = vec![0u8; 65536];
        let n =
            match tokio::time::timeout(std::time::Duration::from_secs(1), socket.read(&mut frame))
                .await
            {
                Ok(Ok(n)) => n,
                _ => break,
            };
        collected.extend_from_slice(&frame[..n]);
        let text = String::from_utf8_lossy(&collected);
        if text.contains("peaks") || text.contains("positionMs") {
            break;
        }
    }
    let message = String::from_utf8_lossy(&collected);
    assert!(
        message.contains("engine.waveform")
            || message.contains("engine.state")
            || message.contains("positionMs"),
        "{message}"
    );
    assert!(message.contains("peaks") || message.contains("positionMs"));
    assert!(!message.contains("data:image"));
    assert!(!message.contains(".png"));
}

#[tokio::test]
async fn null_backend_still_renders_split_cue_and_official_takes_the_output() {
    let dir = TempDir::new().unwrap();
    let opts = EngineOptions {
        audio: AudioPreference::Null,
        ..EngineOptions::default()
    };
    let engine = FileEngine::open(&dir.path().join("engine.sqlite"), opts)
        .await
        .unwrap();
    let a = dir.path().join("a.wav");
    sine(&a, 440.0);
    engine.register_asset(asset("file-a", &a)).await.unwrap();
    let created = engine
        .create_session(CreateSession {
            file_ids: vec!["file-a".into()],
            ..CreateSession::default()
        })
        .await
        .unwrap();
    assert!(created.engine_running);
    assert!(!created.audio_device_open);
    assert_eq!(created.audio_backend, "null");
    assert_eq!(created.route, "split-lr");
    assert_eq!(created.buffer_ms, 10);
    assert_eq!(created.sample_rate, SAMPLE_RATE);
    engine
        .control(ControlOp::Play { deck: DeckId::A })
        .await
        .unwrap();
    assert!(engine.state().await.file_sounding);
    let block = engine.render(BUFFER_FRAMES).await;
    assert_eq!(block.len(), BUFFER_FRAMES * 2);
    let left = channel_rms(&block, 0, 2);
    let right = channel_peak(&block, 1, 2);
    assert!(left > 0.05, "main should be on the left, rms {left}");
    assert!(
        right < 1e-4,
        "cue must stay off the right until PFL, peak {right}"
    );
    let id = created.session_id.clone().unwrap();
    let official = engine
        .handoff_to_official(HandoffOfficial {
            session_id: Some(id),
            recording_id: Some("netease:1".into()),
            preview: Some(true),
            ..HandoffOfficial::default()
        })
        .await
        .unwrap();
    assert_eq!(official.layer, "official");
    assert!(official.official_sounding);
    assert!(!official.file_sounding);
    assert!(!official.audio_device_open);
    assert_eq!(official.audio_backend, "null");
    assert!(engine.exclusivity_ok().await);
    let silent = engine.render(BUFFER_FRAMES).await;
    assert!(
        silent.iter().all(|sample| sample.abs() < 1e-6),
        "file engine must be silent once the official layer owns playback"
    );
}

#[tokio::test]
async fn capture_clock_plays_split_cue_and_stops_for_official() {
    let dir = TempDir::new().unwrap();
    let opts = EngineOptions {
        audio: AudioPreference::Capture,
        ..EngineOptions::default()
    };
    let engine = FileEngine::open(&dir.path().join("engine.sqlite"), opts)
        .await
        .unwrap();
    let a = dir.path().join("a.wav");
    let b = dir.path().join("b.wav");
    sine(&a, 440.0);
    sine(&b, 660.0);
    engine.register_asset(asset("file-a", &a)).await.unwrap();
    engine.register_asset(asset("file-b", &b)).await.unwrap();
    let created = engine
        .create_session(CreateSession {
            file_ids: vec!["file-a".into(), "file-b".into()],
            ..CreateSession::default()
        })
        .await
        .unwrap();
    let id = created.session_id.clone().unwrap();
    assert!(created.audio_device_open);
    assert_eq!(created.audio_backend, "capture");
    assert_eq!(created.route, "split-lr");
    assert!(created.split_locked);
    engine
        .control(ControlOp::Play { deck: DeckId::A })
        .await
        .unwrap();
    let started = engine.state().await.decks.a.position_ms;
    engine.clear_captured_output();
    tokio::time::sleep(std::time::Duration::from_millis(30)).await;
    engine.clear_captured_output();
    tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    let main = engine.captured_output();
    assert!(
        main.len() >= BUFFER_FRAMES * 2 * 4,
        "capture clock wrote too little: {} samples",
        main.len()
    );
    let left = channel_rms(&main, 0, 2);
    let right = channel_peak(&main, 1, 2);
    assert!(left > 0.05, "left/main rms {left}");
    assert!(right < 1e-3, "right/cue peak {right}");
    let moved = engine.state().await.decks.a.position_ms;
    assert!(
        moved > started + 40.0,
        "capture clock should advance playback, {started} -> {moved}"
    );

    engine
        .control(ControlOp::Pause { deck: DeckId::A })
        .await
        .unwrap();
    engine
        .control(ControlOp::Fader {
            deck: DeckId::B,
            value: 0.0,
        })
        .await
        .unwrap();
    engine
        .control(ControlOp::Pfl {
            deck: DeckId::B,
            enabled: true,
        })
        .await
        .unwrap();
    engine
        .control(ControlOp::Play { deck: DeckId::B })
        .await
        .unwrap();
    engine.clear_captured_output();
    tokio::time::sleep(std::time::Duration::from_millis(30)).await;
    engine.clear_captured_output();
    tokio::time::sleep(std::time::Duration::from_millis(150)).await;
    let cue = engine.captured_output();
    assert!(
        cue.len() >= BUFFER_FRAMES * 2 * 4,
        "cue capture {}",
        cue.len()
    );
    let cue_left = channel_peak(&cue, 0, 2);
    let cue_right = channel_rms(&cue, 1, 2);
    assert!(
        cue_left < 1e-3,
        "cue must not leak into the main/left channel, peak {cue_left}"
    );
    assert!(cue_right > 0.05, "right/cue rms {cue_right}");

    let before = engine.state().await.decks.b.position_ms;
    let stamp = std::time::Instant::now();
    for _ in 0..20 {
        engine.tick_20ms().await;
    }
    let elapsed = stamp.elapsed().as_secs_f64() * 1000.0;
    let after = engine.state().await.decks.b.position_ms;
    assert!(
        after - before < elapsed + 80.0,
        "20 ms tick also rendered while capture owns the clock: {before} -> {after} in {elapsed:.1} ms"
    );

    let preserved = engine.preserve(&id).await.unwrap();
    assert!(!preserved.file_sounding);
    assert!(!preserved.audio_device_open);
    assert_eq!(preserved.audio_backend, "null");
    let resumed = engine.resume(&id).await.unwrap();
    assert_eq!(resumed.layer, "file");
    assert!(resumed.audio_device_open);
    assert_eq!(resumed.audio_backend, "capture");
    assert!(resumed.file_sounding);
    assert!(!resumed.official_sounding);

    let official = engine
        .handoff_to_official(HandoffOfficial {
            session_id: Some(id),
            recording_id: Some("netease:1".into()),
            preview: Some(true),
            ..HandoffOfficial::default()
        })
        .await
        .unwrap();
    assert_eq!(official.layer, "official");
    assert!(official.official_sounding && !official.file_sounding);
    assert!(!official.audio_device_open);
    assert_eq!(official.audio_backend, "null");
    assert!(engine.exclusivity_ok().await);
    let frozen = engine.captured_output().len();
    tokio::time::sleep(std::time::Duration::from_millis(40)).await;
    assert_eq!(engine.captured_output().len(), frozen);
}

#[tokio::test]
async fn auto_backend_names_a_real_device_or_stays_null() {
    let dir = TempDir::new().unwrap();
    let engine = open(dir.path()).await;
    let a = dir.path().join("a.wav");
    sine(&a, 440.0);
    engine.register_asset(asset("file-a", &a)).await.unwrap();
    let created = engine
        .create_session(CreateSession {
            file_ids: vec!["file-a".into()],
            ..CreateSession::default()
        })
        .await
        .unwrap();
    assert!(created.engine_running);
    assert_eq!(created.buffer_ms, 10);
    if created.audio_device_open {
        assert!(
            created.audio_backend.starts_with("cpal"),
            "open device should name cpal, got {}",
            created.audio_backend
        );
    } else {
        assert_eq!(created.audio_backend, "null");
    }
    engine
        .control(ControlOp::Play { deck: DeckId::A })
        .await
        .unwrap();
    let playing = engine.state().await;
    assert!(playing.file_sounding);
    assert_eq!(playing.audio_device_open, created.audio_device_open);
    assert_eq!(playing.audio_backend, created.audio_backend);
    assert!(engine.exclusivity_ok().await);
}

async fn http(
    addr: &std::net::SocketAddr,
    method: &str,
    path: &str,
    body: Option<&str>,
) -> (u16, String) {
    let mut socket = tokio::net::TcpStream::connect(addr).await.unwrap();
    let body = body.unwrap_or("");
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    socket.write_all(req.as_bytes()).await.unwrap();
    let mut buf = Vec::new();
    socket.read_to_end(&mut buf).await.unwrap();
    let text = String::from_utf8_lossy(&buf).to_string();
    let status = text
        .split_whitespace()
        .nth(1)
        .unwrap_or("0")
        .parse()
        .unwrap_or(0);
    (status, text)
}

async fn raw_http(addr: std::net::SocketAddr, request: &str) -> String {
    let mut socket = tokio::net::TcpStream::connect(addr).await.unwrap();
    socket.write_all(request.as_bytes()).await.unwrap();
    let mut buf = Vec::new();
    socket.read_to_end(&mut buf).await.unwrap();
    String::from_utf8_lossy(&buf).to_lowercase()
}

#[tokio::test]
async fn packaged_webview_can_read_health_on_ipv4_and_ipv6_loopback() {
    let dir = tempfile::tempdir().unwrap();
    let engine = open(dir.path()).await;
    let bound = serve_on(engine, "127.0.0.1:0").await.unwrap();
    let port = bound.port();

    let v4 = raw_http(
        bound,
        &format!(
            "GET /v1/health HTTP/1.1\r\nHost: localhost:{port}\r\nOrigin: tauri://localhost\r\nConnection: close\r\n\r\n"
        ),
    )
    .await;
    assert!(v4.contains("200"), "{v4}");
    assert!(
        v4.contains("\"ok\":true") || v4.contains("\"ok\": true"),
        "{v4}"
    );
    assert!(
        v4.contains("access-control-allow-origin: tauri://localhost"),
        "{v4}"
    );
    assert!(
        v4.contains("access-control-allow-private-network: true"),
        "{v4}"
    );

    let hidden = raw_http(
        bound,
        &format!(
            "GET /v1/health HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nOrigin: https://example.com\r\nConnection: close\r\n\r\n"
        ),
    )
    .await;
    assert!(hidden.contains("200"), "{hidden}");
    assert!(!hidden.contains("access-control-allow-origin"), "{hidden}");

    let preflight = raw_http(
        bound,
        &format!(
            "OPTIONS /v1/engine/control HTTP/1.1\r\nHost: localhost:{port}\r\nOrigin: tauri://localhost\r\nAccess-Control-Request-Method: POST\r\nAccess-Control-Request-Headers: content-type\r\nConnection: close\r\n\r\n"
        ),
    )
    .await;
    assert!(
        preflight.contains("204") || preflight.contains("200"),
        "{preflight}"
    );
    assert!(
        preflight.contains("access-control-allow-origin: tauri://localhost"),
        "{preflight}"
    );
    assert!(
        preflight.contains("access-control-allow-headers: content-type"),
        "{preflight}"
    );

    let v6 = std::net::SocketAddr::from((std::net::Ipv6Addr::LOCALHOST, port));
    let via_localhost = raw_http(
        v6,
        &format!(
            "GET /v1/health HTTP/1.1\r\nHost: localhost:{port}\r\nOrigin: http://localhost:3000\r\nConnection: close\r\n\r\n"
        ),
    )
    .await;
    assert!(via_localhost.contains("200"), "{via_localhost}");
    assert!(
        via_localhost.contains("access-control-allow-origin: http://localhost:3000"),
        "{via_localhost}"
    );
}

/// After Hours lists Hayden's library, then `hand-off/to-file` and
/// `decks/A/load` with that asset id and `overwrite: false`. The path is only
/// in core's sqlite. Core is already on the file layer, so the engine must not
/// wait on a second official stop.
#[tokio::test]
async fn packaged_library_wav_lands_on_deck_a() {
    let dir = TempDir::new().unwrap();
    let folder = dir.path().join("馬房前置");
    std::fs::create_dir_all(&folder).unwrap();
    let wav = folder.join("J C Richards.wav");
    let other = folder.join("other.wav");
    sine(&wav, 440.0);
    sine(&other, 330.0);
    let asset_id = "6f1c2a40-7b1e-4c1a-9d2e-0a6b5c4d3e2f";
    let other_id = "11111111-2222-4333-8444-555555555555";
    let library = dir.path().join("aloud.db");
    seed_core_library(
        &library,
        &[
            LibraryRow {
                id: asset_id,
                path: &wav,
                title: "J C Richards",
                format: "wav",
                exists: true,
            },
            LibraryRow {
                id: other_id,
                path: &other,
                title: "Other",
                format: "wav",
                exists: true,
            },
        ],
    );

    let posts = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let core = spawn_mock_core("file", 500, Arc::clone(&posts)).await;
    let engine = FileEngine::open(
        &dir.path().join("engine.sqlite"),
        EngineOptions {
            audio: AudioPreference::Null,
            library_db: Some(library),
            core_base: Some(core),
            ..EngineOptions::default()
        },
    )
    .await
    .unwrap();
    let addr = serve_on(engine.clone(), "127.0.0.1:0").await.unwrap();

    let handoff_body = format!(r#"{{"fileId":"{asset_id}","assetId":"{asset_id}","deck":"A"}}"#);
    let (status, text) = tokio::time::timeout(
        std::time::Duration::from_secs(2),
        http(
            &addr,
            "POST",
            "/v1/playback/hand-off/to-file",
            Some(&handoff_body),
        ),
    )
    .await
    .expect("hand-off must not wait on a second core stop");
    assert_eq!(status, 200, "{text}");
    assert!(
        !text.contains("馬房"),
        "filesystem path must stay off the response: {text}"
    );
    assert_eq!(posts.load(std::sync::atomic::Ordering::SeqCst), 0);

    let load_body = format!(r#"{{"fileId":"{asset_id}","overwrite":false}}"#);
    let (status, text) = http(&addr, "POST", "/v1/engine/decks/A/load", Some(&load_body)).await;
    assert_eq!(status, 200, "{text}");
    let state = engine.state().await;
    assert_eq!(state.layer, "file");
    assert!(!state.file_sounding);
    assert!(!state.official_sounding);
    assert!(!state.dual_deck);
    assert_eq!(state.decks.a.file_id.as_deref(), Some(asset_id));
    assert_eq!(state.decks.a.title, "J C Richards");
    assert!(!state.decks.a.playing);
    assert!(state.decks.b.file_id.is_none());

    let replace = format!(r#"{{"fileId":"{other_id}","overwrite":false}}"#);
    let (status, text) = http(&addr, "POST", "/v1/engine/decks/A/load", Some(&replace)).await;
    assert_eq!(status, 409, "{text}");
    assert!(text.contains("ENGINE_CONFLICT"), "{text}");
    assert_eq!(
        engine.state().await.decks.a.file_id.as_deref(),
        Some(asset_id)
    );
}

#[tokio::test]
async fn library_rows_that_are_not_local_files_stay_off_the_deck() {
    let dir = TempDir::new().unwrap();
    let wav = dir.path().join("present.wav");
    sine(&wav, 220.0);
    let library = dir.path().join("aloud.db");
    let missing_id = "aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee";
    let placeholder_id = "bbbbbbbb-cccc-4ddd-8eee-ffffffffffff";
    let stream_id = "cccccccc-dddd-4eee-8fff-000000000000";
    seed_core_library(
        &library,
        &[
            LibraryRow {
                id: placeholder_id,
                path: &wav,
                title: "Placeholder",
                format: "wav",
                exists: false,
            },
            LibraryRow {
                id: stream_id,
                path: Path::new("https://music.163.com/song/media"),
                title: "Stream",
                format: "mp3",
                exists: true,
            },
        ],
    );
    let engine = FileEngine::open(
        &dir.path().join("engine.sqlite"),
        EngineOptions {
            audio: AudioPreference::Null,
            library_db: Some(library),
            ..EngineOptions::default()
        },
    )
    .await
    .unwrap();

    let missing = engine
        .handoff_to_file(HandoffFile {
            file_id: Some(missing_id.into()),
            deck: Some(DeckId::A),
            ..HandoffFile::default()
        })
        .await
        .unwrap_err();
    assert_eq!(missing.code, "FILE_MISSING");

    let placeholder = engine
        .handoff_to_file(HandoffFile {
            file_id: Some(placeholder_id.into()),
            deck: Some(DeckId::A),
            ..HandoffFile::default()
        })
        .await
        .unwrap_err();
    assert_eq!(placeholder.code, "FILE_MISSING");
    assert!(placeholder.to_string().contains("云盘") || placeholder.to_string().contains("缺失"));

    let stream = engine
        .handoff_to_file(HandoffFile {
            file_id: Some(stream_id.into()),
            deck: Some(DeckId::A),
            ..HandoffFile::default()
        })
        .await
        .unwrap_err();
    assert_eq!(stream.code, STREAM_NOT_ALLOWED);
    let state = engine.state().await;
    assert_eq!(state.layer, "idle");
    assert!(state.decks.a.file_id.is_none());
}

#[tokio::test]
async fn fresh_core_handoff_still_gates_loading_a_library_file() {
    let dir = TempDir::new().unwrap();
    let wav = dir.path().join("a.wav");
    sine(&wav, 440.0);
    let asset_id = "6f1c2a40-7b1e-4c1a-9d2e-0a6b5c4d3e2f";
    let library = dir.path().join("aloud.db");
    seed_core_library(
        &library,
        &[LibraryRow {
            id: asset_id,
            path: &wav,
            title: "J C Richards",
            format: "wav",
            exists: true,
        }],
    );
    let posts = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let core = spawn_mock_core("official", 409, Arc::clone(&posts)).await;
    let engine = FileEngine::open(
        &dir.path().join("engine.sqlite"),
        EngineOptions {
            audio: AudioPreference::Null,
            library_db: Some(library),
            core_base: Some(core),
            ..EngineOptions::default()
        },
    )
    .await
    .unwrap();
    let err = engine
        .handoff_to_file(HandoffFile {
            file_id: Some(asset_id.into()),
            asset_id: Some(asset_id.into()),
            deck: Some(DeckId::A),
            ..HandoffFile::default()
        })
        .await
        .unwrap_err();
    assert_eq!(err.code, "ENGINE_HANDOFF_FAILED");
    assert_eq!(posts.load(std::sync::atomic::Ordering::SeqCst), 1);
    let state = engine.state().await;
    assert_eq!(state.layer, "idle");
    assert!(state.decks.a.file_id.is_none());
    assert!(!state.file_sounding);
    assert!(!state.official_sounding);
}

struct LibraryRow<'a> {
    id: &'a str,
    path: &'a Path,
    title: &'a str,
    format: &'a str,
    exists: bool,
}

fn seed_core_library(db: &Path, rows: &[LibraryRow<'_>]) {
    let script = r#"
import sqlite3, sys, json
db = sys.argv[1]
rows = json.loads(sys.argv[2])
conn = sqlite3.connect(db)
conn.execute(
    """CREATE TABLE IF NOT EXISTS assets (
        id TEXT PRIMARY KEY NOT NULL,
        file_path TEXT NOT NULL UNIQUE,
        filename TEXT NOT NULL,
        title TEXT,
        artist TEXT,
        album TEXT,
        duration_ms INTEGER NOT NULL,
        format TEXT NOT NULL,
        sample_rate INTEGER,
        bit_depth INTEGER,
        bitrate_kbps INTEGER,
        file_size INTEGER NOT NULL,
        imported_at TEXT NOT NULL,
        file_modified_at TEXT NOT NULL,
        content_hash TEXT NOT NULL,
        file_exists INTEGER NOT NULL DEFAULT 1
    )"""
)
for row in rows:
    conn.execute(
        """INSERT OR REPLACE INTO assets (
            id, file_path, filename, title, artist, album, duration_ms, format,
            sample_rate, bit_depth, bitrate_kbps, file_size, imported_at,
            file_modified_at, content_hash, file_exists
        ) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?,?,?)""",
        (
            row["id"], row["path"], row["filename"], row["title"], row["artist"], None,
            1000, row["format"], 44100, 16, None, row["size"],
            "2026-01-01T00:00:00Z", "2026-01-01T00:00:00Z", row["id"],
            1 if row["exists"] else 0,
        ),
    )
conn.commit()
"#;
    let payload: Vec<_> = rows
        .iter()
        .map(|row| {
            json!({
                "id": row.id,
                "path": row.path.display().to_string(),
                "filename": row.path.file_name().and_then(|name| name.to_str()).unwrap_or(row.title),
                "title": row.title,
                "artist": "Local",
                "format": row.format,
                "size": std::fs::metadata(row.path).map(|meta| meta.len()).unwrap_or(1),
                "exists": row.exists,
            })
        })
        .collect();
    let output = std::process::Command::new("python3")
        .arg("-c")
        .arg(script)
        .arg(db)
        .arg(serde_json::to_string(&payload).unwrap())
        .output()
        .expect("python3");
    assert!(
        output.status.success(),
        "seed library: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

async fn spawn_mock_core(
    layer: &'static str,
    post_status: u16,
    posts: Arc<std::sync::atomic::AtomicUsize>,
) -> String {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let posts = Arc::clone(&posts);
            tokio::spawn(async move {
                let mut buf = Vec::new();
                let mut tmp = [0u8; 1024];
                loop {
                    let n = socket.read(&mut tmp).await.unwrap_or(0);
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                    if buf.windows(4).any(|mark| mark == b"\r\n\r\n") {
                        break;
                    }
                }
                let req = String::from_utf8_lossy(&buf);
                let (status, body) = if req.starts_with("GET /v1/playback/layer") {
                    (
                        200u16,
                        format!(
                            r#"{{"success":true,"data":{{"activeLayer":"{layer}","handoffState":"idle","officialAvailable":true,"fileAvailable":true}}}}"#
                        ),
                    )
                } else if req.starts_with("POST /v1/playback/hand-off/to-file") {
                    posts.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    if layer == "file" {
                        tokio::time::sleep(std::time::Duration::from_secs(5)).await;
                    }
                    (
                        post_status,
                        r#"{"success":false,"error":{"code":"PLAYBACK_HANDOFF_TARGET_NOT_READY","message":"busy"}}"#
                            .to_string(),
                    )
                } else {
                    (404, r#"{"success":false}"#.to_string())
                };
                let reason = if status == 200 { "OK" } else { "ERR" };
                let resp = format!(
                    "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = socket.write_all(resp.as_bytes()).await;
            });
        }
    });
    format!("http://{addr}")
}
