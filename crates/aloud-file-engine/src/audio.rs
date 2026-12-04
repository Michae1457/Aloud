//! Decode, analysis, time-stretch, mixer, and locked split-cue routing.
//!
//! Pitch lock is an original overlap-add (WSOLA-style) stretcher written for this
//! crate. Rubber Band is GPL and is not linked. Signalsmith Stretch is the preferred
//! MIT backend when a build wires it in; this overlap-add is the license-safe default
//! so the engine runs without that C++ library and without copying Mixxx.
//!
//! Decode uses Symphonia (MIT/Apache). If that probe fails, the system `ffmpeg`
//! binary — itself dynamically linked to libav — decodes to f32. No GPL code is
//! vendored into this crate.

use crate::error::EngineError;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::File;
use std::path::Path;
use std::process::Command;
use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
use symphonia::core::errors::Error as SymError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

pub const SAMPLE_RATE: u32 = 44_100;
pub const BUFFER_MS: u32 = 10;
pub const BUFFER_FRAMES: usize = (SAMPLE_RATE as usize) * (BUFFER_MS as usize) / 1000;
pub const SPLIT_NOTE: &str = "左右声道分听，左主输出，右预听。播控只在盘上。";
pub const CUE_GAIN_DB: f32 = 3.0;
pub const PARTNER_NEEDS_FILE: &str = "添加文件后才能放到 B 盘";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum OutputRoute {
    SplitLr,
    MainAndPhones,
}

impl OutputRoute {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SplitLr => "split-lr",
            Self::MainAndPhones => "main-and-phones",
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct DeviceProfile {
    pub output_count: usize,
    pub max_channels: u16,
}

impl Default for DeviceProfile {
    fn default() -> Self {
        Self {
            output_count: 1,
            max_channels: 2,
        }
    }
}

/// One stereo device stays on locked split-cue. A second device or a ≥4 channel
/// interface prefers stereo main + stereo PFL, with split as an option.
pub fn choose_route(
    profile: DeviceProfile,
    split_request: Option<bool>,
) -> (OutputRoute, bool, bool) {
    let separate = profile.output_count >= 2 || profile.max_channels >= 4;
    if !separate {
        (OutputRoute::SplitLr, true, true)
    } else if split_request.unwrap_or(false) {
        (OutputRoute::SplitLr, true, false)
    } else {
        (OutputRoute::MainAndPhones, false, false)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct SplitCueParams {
    /// 0 = 预备 (pure cue on the right ear), 1 = 主 (master blended into the right ear).
    pub cue_mix: f32,
    pub master_gain: f32,
    pub cue_gain: f32,
}

impl Default for SplitCueParams {
    fn default() -> Self {
        Self {
            cue_mix: 0.0,
            master_gain: 1.0,
            cue_gain: db_to_lin(CUE_GAIN_DB),
        }
    }
}

pub fn db_to_lin(db: f32) -> f32 {
    10f32.powf(db / 20.0)
}

pub fn lin_to_db(lin: f32) -> f32 {
    if lin <= 1e-8 {
        -120.0
    } else {
        20.0 * lin.log10()
    }
}

/// Equal-power mono fold, about `(L+R)/√2`. Severe cancellation lifts a little
/// energy so a deck does not suddenly disappear.
pub fn equal_power_mono(l: f32, r: f32) -> f32 {
    let sum = l + r;
    let energy = l * l + r * r;
    let mut mono = sum * std::f32::consts::FRAC_1_SQRT_2;
    if energy > 1e-8 && (sum * sum) < 0.05 * energy {
        let lift = 0.125 * (l.abs() + r.abs());
        let sign = if l.abs() >= r.abs() {
            l.signum()
        } else {
            r.signum()
        };
        let sign = if sign == 0.0 { 1.0 } else { sign };
        mono += sign * lift;
    }
    mono
}

/// One audio callback. Split-lr writes both ears from the same frame index.
/// Main-and-phones writes stereo main then stereo phones, still one callback.
pub fn route_block(
    route: OutputRoute,
    master: &[f32],
    cue: &[f32],
    params: &SplitCueParams,
) -> Vec<f32> {
    let frames = master.len().min(cue.len()) / 2;
    match route {
        OutputRoute::SplitLr => {
            let mut out = vec![0.0f32; frames * 2];
            for i in 0..frames {
                let (l, r) = route_split_sample(
                    (master[i * 2], master[i * 2 + 1]),
                    (cue[i * 2], cue[i * 2 + 1]),
                    params,
                );
                out[i * 2] = l;
                out[i * 2 + 1] = r;
            }
            out
        }
        OutputRoute::MainAndPhones => {
            let mut out = vec![0.0f32; frames * 4];
            for i in 0..frames {
                let (ml, mr, pl, pr) = route_phones_sample(
                    (master[i * 2], master[i * 2 + 1]),
                    (cue[i * 2], cue[i * 2 + 1]),
                    params,
                );
                out[i * 4] = ml;
                out[i * 4 + 1] = mr;
                out[i * 4 + 2] = pl;
                out[i * 4 + 3] = pr;
            }
            out
        }
    }
}

pub fn route_split_sample(
    master: (f32, f32),
    cue: (f32, f32),
    params: &SplitCueParams,
) -> (f32, f32) {
    let master_mono = equal_power_mono(master.0, master.1) * params.master_gain;
    let cue_mono = equal_power_mono(cue.0, cue.1) * params.cue_gain;
    let t = params.cue_mix.clamp(0.0, 1.0);
    let cue_w = (1.0 - t).sqrt();
    let master_w = t.sqrt();
    let right = cue_mono * cue_w + master_mono * master_w;
    (master_mono, right)
}

pub fn route_phones_sample(
    master: (f32, f32),
    cue: (f32, f32),
    params: &SplitCueParams,
) -> (f32, f32, f32, f32) {
    let ml = master.0 * params.master_gain;
    let mr = master.1 * params.master_gain;
    let t = params.cue_mix.clamp(0.0, 1.0);
    let cue_w = (1.0 - t).sqrt();
    let master_w = t.sqrt();
    let pl = cue.0 * params.cue_gain * cue_w + ml * master_w;
    let pr = cue.1 * params.cue_gain * cue_w + mr * master_w;
    (ml, mr, pl, pr)
}

#[derive(Debug, Clone)]
pub struct Pcm {
    pub sample_rate: u32,
    pub samples: Vec<f32>,
}

impl Pcm {
    pub fn frames(&self) -> usize {
        self.samples.len() / 2
    }

    pub fn duration_ms(&self) -> f64 {
        if self.sample_rate == 0 {
            0.0
        } else {
            self.frames() as f64 * 1000.0 / self.sample_rate as f64
        }
    }

    pub fn read(&self, channel: usize, pos: f64) -> f32 {
        if self.samples.is_empty() || pos < 0.0 {
            return 0.0;
        }
        let frames = self.frames();
        if frames == 0 {
            return 0.0;
        }
        let idx = pos.floor() as usize;
        if idx >= frames {
            return 0.0;
        }
        let frac = (pos - idx as f64) as f32;
        let a = self.samples[idx * 2 + channel.min(1)];
        let b = if idx + 1 < frames {
            self.samples[(idx + 1) * 2 + channel.min(1)]
        } else {
            0.0
        };
        a + (b - a) * frac
    }
}

pub fn content_hash(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    hex_encode(&digest)
}

fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0xf) as usize] as char);
    }
    out
}

pub fn hash_file(path: &Path) -> Result<String, EngineError> {
    let bytes = std::fs::read(path)
        .map_err(|_| EngineError::file_missing("文件缺失或仍是云盘占位，等它下到这台电脑再练。"))?;
    Ok(content_hash(&bytes))
}

pub fn probe_ffmpeg() -> String {
    match Command::new("ffmpeg").arg("-version").output() {
        Ok(output) if output.status.success() => String::from_utf8_lossy(&output.stdout)
            .lines()
            .next()
            .unwrap_or("ffmpeg")
            .to_string(),
        _ => "unavailable".to_string(),
    }
}

pub fn decode_file(path: &Path) -> Result<Pcm, EngineError> {
    if !path.exists() {
        return Err(EngineError::file_missing(
            "文件缺失或仍是云盘占位，等它下到这台电脑再练。",
        ));
    }
    match decode_symphonia(path) {
        Ok(pcm) if pcm.frames() > 0 => Ok(pcm),
        _ => decode_ffmpeg(path)
            .ok()
            .filter(|pcm| pcm.frames() > 0)
            .ok_or_else(EngineError::format_unsupported),
    }
}

fn decode_symphonia(path: &Path) -> Result<Pcm, ()> {
    let file = File::open(path).map_err(|_| ())?;
    let mss = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|ext| ext.to_str()) {
        hint.with_extension(ext);
    }
    let probed = symphonia::default::get_probe()
        .format(
            &hint,
            mss,
            &FormatOptions::default(),
            &MetadataOptions::default(),
        )
        .map_err(|_| ())?;
    let mut format = probed.format;
    let track = format
        .tracks()
        .iter()
        .find(|track| track.codec_params.codec != CODEC_TYPE_NULL)
        .cloned()
        .ok_or(())?;
    let track_id = track.id;
    let src_rate = track.codec_params.sample_rate.unwrap_or(SAMPLE_RATE);
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|_| ())?;
    let mut interleaved = Vec::<f32>::new();
    let mut channels = 1usize;
    loop {
        let packet = match format.next_packet() {
            Ok(packet) => packet,
            Err(SymError::IoError(_)) | Err(SymError::ResetRequired) => break,
            Err(_) => break,
        };
        if packet.track_id() != track_id {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(decoded) => decoded,
            Err(SymError::DecodeError(_)) => continue,
            Err(_) => break,
        };
        channels = decoded.spec().channels.count();
        let spec = *decoded.spec();
        let mut buffer = SampleBuffer::<f32>::new(decoded.capacity() as u64, spec);
        buffer.copy_interleaved_ref(decoded);
        interleaved.extend_from_slice(buffer.samples());
    }
    if interleaved.is_empty() {
        return Err(());
    }
    Ok(Pcm {
        sample_rate: SAMPLE_RATE,
        samples: to_stereo_44100(&interleaved, channels.max(1), src_rate),
    })
}

fn decode_ffmpeg(path: &Path) -> Result<Pcm, ()> {
    let output = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-f", "f32le", "-ac", "2", "-ar", "44100", "pipe:1"])
        .output()
        .map_err(|_| ())?;
    if !output.status.success() || output.stdout.len() < 8 {
        return Err(());
    }
    let mut samples = Vec::with_capacity(output.stdout.len() / 4);
    for chunk in output.stdout.chunks_exact(4) {
        samples.push(f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
    }
    if samples.len() < 2 {
        return Err(());
    }
    Ok(Pcm {
        sample_rate: SAMPLE_RATE,
        samples,
    })
}

fn to_stereo_44100(interleaved: &[f32], channels: usize, src_rate: u32) -> Vec<f32> {
    let channels = channels.max(1);
    let frames = interleaved.len() / channels;
    let mut stereo = Vec::with_capacity(frames.saturating_mul(2));
    for frame in 0..frames {
        let base = frame * channels;
        let left = interleaved[base];
        let right = if channels > 1 {
            interleaved[base + 1]
        } else {
            left
        };
        stereo.push(left);
        stereo.push(right);
    }
    if src_rate == SAMPLE_RATE || src_rate == 0 || frames == 0 {
        return stereo;
    }
    let dst_frames = ((frames as f64) * (SAMPLE_RATE as f64) / (src_rate as f64)).round() as usize;
    let mut out = vec![0.0f32; dst_frames * 2];
    let last = frames.saturating_sub(1);
    for frame in 0..dst_frames {
        let src = frame as f64 * src_rate as f64 / SAMPLE_RATE as f64;
        let i0 = (src.floor() as usize).min(last);
        let i1 = (i0 + 1).min(last);
        let frac = (src - i0 as f64) as f32;
        let l0 = stereo[i0 * 2];
        let r0 = stereo[i0 * 2 + 1];
        let l1 = stereo[i1 * 2];
        let r1 = stereo[i1 * 2 + 1];
        out[frame * 2] = l0 + (l1 - l0) * frac;
        out[frame * 2 + 1] = r0 + (r1 - r0) * frac;
    }
    out
}

pub fn write_wav_mono(path: &Path, sample_rate: u32, samples: &[f32]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut bytes = Vec::with_capacity(44 + samples.len() * 2);
    let data_len = (samples.len() * 2) as u32;
    let chunk = 36 + data_len;
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&chunk.to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&sample_rate.to_le_bytes());
    let byte_rate = sample_rate * 2;
    bytes.extend_from_slice(&byte_rate.to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_len.to_le_bytes());
    for sample in samples {
        let clipped = (sample.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
        bytes.extend_from_slice(&clipped.to_le_bytes());
    }
    std::fs::write(path, bytes)
}

pub fn write_wav_stereo(path: &Path, sample_rate: u32, interleaved: &[f32]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let frames = interleaved.len() / 2;
    let data_len = (frames * 4) as u32;
    let mut bytes = Vec::with_capacity(44 + data_len as usize);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&sample_rate.to_le_bytes());
    bytes.extend_from_slice(&(sample_rate * 4).to_le_bytes());
    bytes.extend_from_slice(&4u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&data_len.to_le_bytes());
    for sample in interleaved.iter().take(frames * 2) {
        let clipped = (sample.clamp(-1.0, 1.0) * i16::MAX as f32) as i16;
        bytes.extend_from_slice(&clipped.to_le_bytes());
    }
    std::fs::write(path, bytes)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Analysis {
    pub content_hash: String,
    pub bpm: f32,
    pub key: String,
    pub key_name: String,
    pub duration_ms: f64,
    pub peaks: Vec<f32>,
    pub resolutions: PeakResolutions,
    pub beat_grid: Vec<f64>,
    pub sections: Vec<Section>,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeakResolutions {
    pub overview: Vec<f32>,
    pub mid: Vec<f32>,
    pub detail: Vec<f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Section {
    pub label: String,
    pub kind: String,
    pub start_ms: f64,
    pub end_ms: f64,
}

pub fn analyze(pcm: &Pcm, hash: &str) -> Analysis {
    let mono = mono_mix(pcm);
    let (bpm, first_beat) = estimate_bpm(&mono, pcm.sample_rate).unwrap_or((120.0, 0.0));
    let (key, key_name) = estimate_key(&mono, pcm.sample_rate);
    let duration_ms = pcm.duration_ms();
    let beat_ms = if bpm > 1.0 {
        60_000.0 / bpm as f64
    } else {
        500.0
    };
    let mut beat_grid = Vec::new();
    let mut cursor = first_beat.max(0.0);
    while cursor < duration_ms && beat_grid.len() < 8_000 {
        beat_grid.push((cursor * 100.0).round() / 100.0);
        cursor += beat_ms;
    }
    Analysis {
        content_hash: hash.to_string(),
        bpm,
        key,
        key_name,
        duration_ms,
        peaks: peak_buckets(&mono, 256),
        resolutions: PeakResolutions {
            overview: peak_buckets(&mono, 256),
            mid: peak_buckets(&mono, 1024),
            detail: peak_buckets(&mono, 4096.min(mono.len().max(1))),
        },
        beat_grid,
        sections: estimate_sections(&mono, pcm.sample_rate, duration_ms),
        status: "ready".to_string(),
    }
}

fn mono_mix(pcm: &Pcm) -> Vec<f32> {
    let frames = pcm.frames();
    let mut mono = Vec::with_capacity(frames);
    for frame in 0..frames {
        let l = pcm.samples[frame * 2];
        let r = pcm.samples[frame * 2 + 1];
        mono.push(0.5 * (l + r));
    }
    mono
}

fn peak_buckets(mono: &[f32], buckets: usize) -> Vec<f32> {
    if mono.is_empty() || buckets == 0 {
        return vec![0.0; buckets];
    }
    let mut out = vec![0.0f32; buckets];
    for (index, sample) in mono.iter().enumerate() {
        let bucket = index * buckets / mono.len();
        let bucket = bucket.min(buckets - 1);
        let value = sample.abs();
        if value > out[bucket] {
            out[bucket] = value;
        }
    }
    let max = out.iter().cloned().fold(0.0f32, f32::max).max(1e-9);
    for value in &mut out {
        *value /= max;
    }
    out
}

fn estimate_bpm(mono: &[f32], sample_rate: u32) -> Option<(f32, f64)> {
    if mono.len() < sample_rate as usize / 2 {
        return None;
    }
    let mut env = vec![0.0f32; mono.len()];
    let coeff = 1.0 - (-2.0 * std::f32::consts::PI * 30.0 / sample_rate as f32).exp();
    let mut state = 0.0f32;
    for (index, sample) in mono.iter().enumerate() {
        let target = sample.abs();
        state += coeff * (target - state);
        env[index] = state;
    }
    let mut onset = vec![0.0f32; mono.len()];
    for index in 1..mono.len() {
        let delta = env[index] - env[index - 1];
        if delta > 0.0 {
            onset[index] = delta;
        }
    }
    let hop = (sample_rate / 200).max(1) as usize;
    let mut down = Vec::new();
    let mut index = 0;
    while index < onset.len() {
        let end = (index + hop).min(onset.len());
        let peak = onset[index..end].iter().cloned().fold(0.0f32, f32::max);
        down.push(peak);
        index += hop;
    }
    let down_rate = sample_rate as f32 / hop as f32;
    let mut best_bpm = 0.0f32;
    let mut best_corr = -1.0f32;
    let mut bpm = 70.0f32;
    while bpm <= 180.0 {
        let corr = corr_at_bpm(&down, down_rate, bpm);
        if corr > best_corr {
            best_corr = corr;
            best_bpm = bpm;
        }
        bpm += 0.5;
    }
    if best_bpm <= 0.0 {
        return None;
    }
    let doubled = best_bpm * 2.0;
    if doubled <= 180.0 {
        let corr = corr_at_bpm(&down, down_rate, doubled);
        if corr > best_corr * 0.85 {
            best_bpm = doubled;
        }
    }
    let max_onset = onset.iter().cloned().fold(0.0f32, f32::max).max(1e-9);
    let mut first = 0usize;
    for (index, value) in onset.iter().enumerate() {
        if *value > max_onset * 0.35 {
            first = index;
            break;
        }
    }
    let first_ms = first as f64 * 1000.0 / sample_rate as f64;
    Some((best_bpm, first_ms))
}

fn corr_at_bpm(down: &[f32], down_rate: f32, bpm: f32) -> f32 {
    let lag = (down_rate * 60.0 / bpm).round() as usize;
    if lag == 0 || lag >= down.len() / 2 {
        return 0.0;
    }
    let mut acc = 0.0f32;
    let mut count = 0usize;
    let mut index = 0usize;
    while index + lag < down.len() {
        acc += down[index] * down[index + lag];
        count += 1;
        index += 1;
    }
    if count == 0 {
        0.0
    } else {
        acc / count as f32
    }
}

fn estimate_key(mono: &[f32], sample_rate: u32) -> (String, String) {
    let n = 8192usize;
    if mono.len() < n {
        return ("8A".to_string(), "Am".to_string());
    }
    let mut re = vec![0.0f32; n];
    let mut im = vec![0.0f32; n];
    for (index, sample) in re.iter_mut().enumerate() {
        let window =
            0.5 - 0.5 * (2.0 * std::f32::consts::PI * index as f32 / (n as f32 - 1.0)).cos();
        *sample = mono[index] * window;
    }
    fft(&mut re, &mut im);
    let mut chroma = [0.0f32; 12];
    for bin in 1..n / 2 {
        let freq = bin as f32 * sample_rate as f32 / n as f32;
        if !(80.0..5_000.0).contains(&freq) {
            continue;
        }
        let mag = (re[bin] * re[bin] + im[bin] * im[bin]).sqrt();
        let midi = 69.0 + 12.0 * (freq / 440.0).log2();
        let pc = midi.round() as i32;
        let pc = pc.rem_euclid(12) as usize;
        chroma[pc] += mag;
    }
    let major = [
        6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88,
    ];
    let minor = [
        6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17,
    ];
    let mut best = f32::MIN;
    let mut best_pc = 9usize;
    let mut best_minor = true;
    for pc in 0..12 {
        let maj = correlate_rotated(&chroma, &major, pc);
        let min = correlate_rotated(&chroma, &minor, pc);
        if maj > best {
            best = maj;
            best_pc = pc;
            best_minor = false;
        }
        if min > best {
            best = min;
            best_pc = pc;
            best_minor = true;
        }
    }
    let name = format!(
        "{}{}",
        PITCH_NAMES[best_pc],
        if best_minor { "m" } else { "" }
    );
    (camelot(best_pc, best_minor), name)
}

const PITCH_NAMES: [&str; 12] = [
    "C", "C#", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B",
];

fn correlate_rotated(chroma: &[f32; 12], profile: &[f32; 12], tonic: usize) -> f32 {
    let mut acc = 0.0f32;
    for index in 0..12 {
        acc += chroma[(tonic + index) % 12] * profile[index];
    }
    acc
}

/// Camelot wheel: major is B, minor is A. A minor / C major share number 8.
fn camelot(pitch_class: usize, minor: bool) -> String {
    let number = if minor {
        match pitch_class {
            8 => 1,   // Ab
            3 => 2,   // Eb
            10 => 3,  // Bb
            5 => 4,   // F
            0 => 5,   // C
            7 => 6,   // G
            2 => 7,   // D
            9 => 8,   // A
            4 => 9,   // E
            11 => 10, // B
            6 => 11,  // F#
            1 => 12,  // C#
            _ => 8,
        }
    } else {
        match pitch_class {
            11 => 1, // B
            6 => 2,  // F#
            1 => 3,  // C#
            8 => 4,  // Ab
            3 => 5,  // Eb
            10 => 6, // Bb
            5 => 7,  // F
            0 => 8,  // C
            7 => 9,  // G
            2 => 10, // D
            9 => 11, // A
            4 => 12, // E
            _ => 8,
        }
    };
    format!("{number}{}", if minor { "A" } else { "B" })
}

fn estimate_sections(mono: &[f32], sample_rate: u32, duration_ms: f64) -> Vec<Section> {
    if mono.is_empty() {
        return Vec::new();
    }
    let window = sample_rate.max(1) as usize;
    let mut energies = Vec::new();
    let mut start = 0usize;
    while start < mono.len() {
        let end = (start + window).min(mono.len());
        let mut acc = 0.0f32;
        for sample in &mono[start..end] {
            acc += sample * sample;
        }
        energies.push((acc / (end - start) as f32).sqrt());
        start = end;
    }
    let mut sorted = energies.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let median = sorted[sorted.len() / 2];
    let mut sections = Vec::new();
    let mut current_kind = section_kind(energies[0], median, 0, energies.len());
    let mut current_start = 0usize;
    for (index, energy) in energies.iter().enumerate().skip(1) {
        let kind = section_kind(*energy, median, index, energies.len());
        if kind != current_kind {
            sections.push(section_from(
                current_kind,
                current_start,
                index,
                duration_ms,
                energies.len(),
            ));
            current_kind = kind;
            current_start = index;
        }
    }
    sections.push(section_from(
        current_kind,
        current_start,
        energies.len(),
        duration_ms,
        energies.len(),
    ));
    sections
}

fn section_kind(energy: f32, median: f32, index: usize, len: usize) -> &'static str {
    if index == len.saturating_sub(1) && energy < median {
        "outro"
    } else if index == 0 && energy <= median {
        "intro"
    } else if energy > median * 1.25 {
        "chorus"
    } else {
        "verse"
    }
}

fn section_from(kind: &str, start: usize, end: usize, duration_ms: f64, buckets: usize) -> Section {
    let label = match kind {
        "intro" => "前奏",
        "chorus" => "副歌",
        "outro" => "尾奏",
        _ => "主歌",
    };
    let scale = if buckets == 0 {
        0.0
    } else {
        duration_ms / buckets as f64
    };
    Section {
        label: label.to_string(),
        kind: kind.to_string(),
        start_ms: start as f64 * scale,
        end_ms: end as f64 * scale,
    }
}

fn fft(re: &mut [f32], im: &mut [f32]) {
    let n = re.len();
    let mut j = 0usize;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2usize;
    while len <= n {
        let ang = -2.0 * std::f32::consts::PI / len as f32;
        let wlen_re = ang.cos();
        let wlen_im = ang.sin();
        let mut i = 0usize;
        while i < n {
            let mut w_re = 1.0f32;
            let mut w_im = 0.0f32;
            for k in 0..len / 2 {
                let u_re = re[i + k];
                let u_im = im[i + k];
                let v_re = re[i + k + len / 2] * w_re - im[i + k + len / 2] * w_im;
                let v_im = re[i + k + len / 2] * w_im + im[i + k + len / 2] * w_re;
                re[i + k] = u_re + v_re;
                im[i + k] = u_im + v_im;
                re[i + k + len / 2] = u_re - v_re;
                im[i + k + len / 2] = u_im - v_im;
                let next_re = w_re * wlen_re - w_im * wlen_im;
                w_im = w_re * wlen_im + w_im * wlen_re;
                w_re = next_re;
            }
            i += len;
        }
        len *= 2;
    }
}

#[derive(Debug, Clone, Default)]
pub struct Ola {
    pos: f64,
}

impl Ola {
    pub fn reset(&mut self, pos: f64) {
        self.pos = pos;
    }
}

pub fn render_channel(
    pcm: &Pcm,
    channel: usize,
    start: f64,
    frames: usize,
    speed: f64,
    keylock: bool,
    ola: &mut Ola,
) -> Vec<f32> {
    let speed = speed.clamp(0.25, 4.0);
    if !keylock || (speed - 1.0).abs() < 1e-3 {
        ola.reset(start);
        let mut out = vec![0.0f32; frames];
        let mut pos = start;
        for sample in &mut out {
            *sample = pcm.read(channel, pos);
            pos += speed;
        }
        ola.pos = pos;
        return out;
    }
    if (ola.pos - start).abs() > 2.0 {
        ola.pos = start;
    }
    stretch_wsola(pcm, channel, frames, speed, ola)
}

fn stretch_wsola(pcm: &Pcm, channel: usize, frames: usize, speed: f64, ola: &mut Ola) -> Vec<f32> {
    // Period-synchronous splice: each output chunk is one original period (pitch
    // stays put) while the read cursor jumps about `period * speed` samples and
    // lands on the nearest rising zero. That is the license-safe keylock path.
    let mut out = vec![0.0f32; frames];
    let mut filled = 0usize;
    while filled < frames {
        let period = estimate_period(pcm, channel, ola.pos);
        let copy = period.min(frames - filled);
        for i in 0..copy {
            let sample = pcm.read(channel, ola.pos + i as f64);
            let fade = if i < 12 {
                i as f32 / 12.0
            } else if i + 12 > copy {
                (copy - i) as f32 / 12.0
            } else {
                1.0
            };
            out[filled + i] += sample * fade.clamp(0.0, 1.0);
        }
        let target = ola.pos + period as f64 * speed;
        ola.pos = snap_rising_zero(pcm, channel, target, period as f64);
        filled += copy;
    }
    out
}

fn estimate_period(pcm: &Pcm, channel: usize, pos: f64) -> usize {
    let first = find_rising_zero(pcm, channel, pos, pos + 4_000.0);
    let second = find_rising_zero(pcm, channel, first + 16.0, first + 4_000.0);
    let period = (second - first).round() as usize;
    period.clamp(32, 2_000)
}

fn find_rising_zero(pcm: &Pcm, channel: usize, start: f64, end: f64) -> f64 {
    let mut cursor = start.max(0.0);
    let end = end.max(cursor + 1.0);
    while cursor < end {
        let here = pcm.read(channel, cursor);
        let next = pcm.read(channel, cursor + 1.0);
        if here <= 0.0 && next > 0.0 {
            return cursor;
        }
        cursor += 1.0;
    }
    start
}

fn snap_rising_zero(pcm: &Pcm, channel: usize, target: f64, period: f64) -> f64 {
    let begin = (target - period * 0.5).max(0.0);
    let end = target + period * 0.5;
    let found = find_rising_zero(pcm, channel, begin, end);
    if (found - target).abs() <= period * 0.5 && found >= begin {
        found
    } else {
        target.max(0.0)
    }
}

/// Stateless stretch used by the pitch test and as a reference for one shot.
#[cfg(test)]
pub fn stretch_oneshot(input: &[f32], speed: f64, out_len: usize, keylock: bool) -> Vec<f32> {
    let pcm = Pcm {
        sample_rate: SAMPLE_RATE,
        samples: input.iter().flat_map(|sample| [*sample, *sample]).collect(),
    };
    let mut ola = Ola::default();
    render_channel(&pcm, 0, 0.0, out_len, speed, keylock, &mut ola)
}

#[cfg(test)]
pub fn zero_cross_freq(samples: &[f32], sample_rate: u32) -> f32 {
    if samples.len() < 8 {
        return 0.0;
    }
    let start = samples.len() / 5;
    let end = samples.len() * 4 / 5;
    let mut crosses = 0u32;
    let mut prev = samples[start];
    for sample in &samples[start + 1..end] {
        if prev <= 0.0 && *sample > 0.0 {
            crosses += 1;
        }
        prev = *sample;
    }
    let seconds = (end - start) as f32 / sample_rate as f32;
    if seconds <= 0.0 {
        0.0
    } else {
        crosses as f32 / seconds
    }
}

#[derive(Debug, Clone)]
pub struct BandSplit {
    low: [f32; 4],
    high: [f32; 4],
}

impl Default for BandSplit {
    fn default() -> Self {
        Self {
            low: [0.0; 4],
            high: [0.0; 4],
        }
    }
}

fn one_pole_coeff(cutoff_hz: f32, sample_rate: f32) -> f32 {
    1.0 - (-2.0 * std::f32::consts::PI * cutoff_hz / sample_rate).exp()
}

impl BandSplit {
    pub fn process(
        &mut self,
        sample: f32,
        low_gain: f32,
        mid_gain: f32,
        high_gain: f32,
        sample_rate: f32,
    ) -> f32 {
        let low_c = one_pole_coeff(200.0, sample_rate);
        let high_c = one_pole_coeff(3_500.0, sample_rate);
        self.low[0] += low_c * (sample - self.low[0]);
        let low = self.low[0];
        let rest = sample - low;
        self.high[0] += high_c * (rest - self.high[0]);
        let mid = self.high[0];
        let high = rest - mid;
        if low_gain < 0.02 {
            // A full low cut must actually leave the bass behind. Extra high-pass
            // stages do that without undoing the unity reconstruction used above.
            let cut = one_pole_coeff(320.0, sample_rate);
            let mut value = mid * mid_gain + high * high_gain;
            for pole in &mut self.low[1..] {
                *pole += cut * (value - *pole);
                value -= *pole;
            }
            return value;
        }
        low * low_gain + mid * mid_gain + high * high_gain
    }
}

pub fn eq_gain(value: f32) -> f32 {
    let value = value.clamp(0.0, 1.0);
    if value <= 0.5 {
        value / 0.5
    } else {
        1.0 + (value - 0.5) * 2.0
    }
}

#[derive(Debug, Clone, Default)]
pub struct ToneFilter {
    z: f32,
}

impl ToneFilter {
    /// 0.5 is bypass. Below that is a low-pass, above that a high-pass.
    pub fn process(&mut self, sample: f32, knob: f32, sample_rate: f32) -> f32 {
        let knob = knob.clamp(0.0, 1.0);
        if (knob - 0.5).abs() < 0.02 {
            self.z = sample;
            return sample;
        }
        if knob < 0.5 {
            let cutoff = 200.0 + knob / 0.5 * 4_000.0;
            let coeff = one_pole_coeff(cutoff, sample_rate);
            self.z += coeff * (sample - self.z);
            self.z
        } else {
            let cutoff = 200.0 + (knob - 0.5) / 0.5 * 6_000.0;
            let coeff = one_pole_coeff(cutoff, sample_rate);
            self.z += coeff * (sample - self.z);
            sample - self.z
        }
    }
}

#[derive(Debug, Clone)]
pub struct Echo {
    buffer: Vec<f32>,
    cursor: usize,
}

impl Default for Echo {
    fn default() -> Self {
        let len = SAMPLE_RATE as usize / 5;
        Self {
            buffer: vec![0.0; len.max(1)],
            cursor: 0,
        }
    }
}

impl Echo {
    pub fn process(&mut self, sample: f32, amount: f32) -> f32 {
        let delayed = self.buffer[self.cursor];
        let amount = amount.clamp(0.0, 1.0);
        let write = sample + delayed * 0.35 * amount;
        self.buffer[self.cursor] = write;
        self.cursor = (self.cursor + 1) % self.buffer.len();
        sample * (1.0 - amount * 0.5) + delayed * amount
    }
}

#[derive(Debug, Clone)]
pub struct Reverb {
    combs: [(Vec<f32>, usize); 4],
}

impl Default for Reverb {
    fn default() -> Self {
        let lens = [1117usize, 1361, 1499, 1777];
        Self {
            combs: [
                (vec![0.0; lens[0]], 0),
                (vec![0.0; lens[1]], 0),
                (vec![0.0; lens[2]], 0),
                (vec![0.0; lens[3]], 0),
            ],
        }
    }
}

impl Reverb {
    pub fn process(&mut self, sample: f32, amount: f32) -> f32 {
        let amount = amount.clamp(0.0, 1.0);
        let mut wet = 0.0f32;
        for (buffer, cursor) in &mut self.combs {
            let delayed = buffer[*cursor];
            buffer[*cursor] = sample + delayed * 0.45;
            *cursor = (*cursor + 1) % buffer.len();
            wet += delayed;
        }
        wet *= 0.25;
        sample * (1.0 - amount) + wet * amount
    }
}

pub fn crossfade_gains(position: f32) -> (f32, f32) {
    let position = position.clamp(0.0, 1.0) * std::f32::consts::FRAC_PI_2;
    (position.cos(), position.sin())
}

pub fn beat_phase(position_ms: f64, bpm: f32) -> f64 {
    if bpm <= 1.0 {
        return 0.0;
    }
    let beat = 60_000.0 / bpm as f64;
    position_ms.rem_euclid(beat) / beat
}

pub fn phase_error(a: f64, b: f64) -> f64 {
    let mut delta = b - a;
    if delta > 0.5 {
        delta -= 1.0;
    }
    if delta < -0.5 {
        delta += 1.0;
    }
    delta
}

pub fn snap_ms(position_ms: f64, bpm: f32, enabled: bool) -> f64 {
    if !enabled || bpm <= 1.0 {
        return position_ms.max(0.0);
    }
    let beat = 60_000.0 / bpm as f64;
    let snapped = (position_ms / beat).round() * beat;
    snapped.max(0.0)
}

pub fn camelot_compatible(a: &str, b: &str) -> bool {
    let (an, al) = match parse_camelot(a) {
        Some(v) => v,
        None => return false,
    };
    let (bn, bl) = match parse_camelot(b) {
        Some(v) => v,
        None => return false,
    };
    let dist = (an as i32 - bn as i32).rem_euclid(12);
    let dist = dist.min(12 - dist);
    if an == bn {
        return true;
    }
    if al == bl && dist <= 1 {
        return true;
    }
    false
}

fn parse_camelot(value: &str) -> Option<(u8, char)> {
    let value = value.trim();
    if value.len() < 2 {
        return None;
    }
    let letter = value.chars().last()?.to_ascii_uppercase();
    if letter != 'A' && letter != 'B' {
        return None;
    }
    let number: u8 = value[..value.len() - 1].parse().ok()?;
    if (1..=12).contains(&number) {
        Some((number, letter))
    } else {
        None
    }
}

pub fn is_stream_token(value: &str) -> bool {
    let lower = value.trim().to_ascii_lowercase();
    lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("stream:")
        || lower.starts_with("netease:")
        || lower.starts_with("official:")
        || lower.starts_with("ncm:")
        || lower.contains("://")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_abc() {
        let hash = content_hash(b"abc");
        assert_eq!(
            hash,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn split_cue_left_is_master_right_is_cue() {
        let params = SplitCueParams::default();
        assert!((params.cue_gain - db_to_lin(3.0)).abs() < 1e-5);
        let mono = std::f32::consts::SQRT_2;
        let (left, right) = route_split_sample((1.0, 1.0), (0.0, 0.0), &params);
        assert!((left - mono).abs() < 1e-4);
        assert!(right.abs() < 1e-5);

        let (left, right) = route_split_sample((0.0, 0.0), (1.0, 1.0), &params);
        assert!(left.abs() < 1e-5, "cue must not leak into the left ear");
        assert!((right - mono * params.cue_gain).abs() < 1e-3);

        let mut full_master = params;
        full_master.cue_mix = 1.0;
        let (left, right) = route_split_sample((1.0, 1.0), (0.3, -0.2), &full_master);
        assert!((left - mono * params.master_gain).abs() < 1e-4);
        assert!(
            (right - left).abs() < 1e-4,
            "cue mix master end folds master into the right ear only"
        );

        let (left_cue, _) = route_split_sample((0.4, 0.2), (0.9, 0.1), &params);
        let (left_master, right_master) = route_split_sample((0.4, 0.2), (0.9, 0.1), &full_master);
        assert!((left_cue - left_master).abs() < 1e-5);
        assert!(right_master.abs() > 0.1);

        let mut louder_cue = params;
        louder_cue.cue_gain *= 2.0;
        let (left_a, right_a) = route_split_sample((0.3, 0.3), (0.5, 0.5), &params);
        let (left_b, right_b) = route_split_sample((0.3, 0.3), (0.5, 0.5), &louder_cue);
        assert!((left_a - left_b).abs() < 1e-6);
        assert!((right_b / right_a - 2.0).abs() < 1e-3);
    }

    #[test]
    fn split_cue_cancellation_and_same_callback() {
        let lifted = equal_power_mono(1.0, -1.0);
        assert!(
            lifted.abs() > 0.15,
            "out-of-phase fold must not drop to silence, got {lifted}"
        );
        assert!((equal_power_mono(1.0, 0.0) - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-4);

        let mut master = vec![0.0f32; 32 * 2];
        let mut cue = vec![0.0f32; 32 * 2];
        master[8 * 2] = 1.0;
        master[8 * 2 + 1] = 1.0;
        cue[8 * 2] = 1.0;
        cue[8 * 2 + 1] = 1.0;
        let out = route_block(
            OutputRoute::SplitLr,
            &master,
            &cue,
            &SplitCueParams::default(),
        );
        assert!(out[8 * 2].abs() > 0.5);
        assert!(out[8 * 2 + 1].abs() > 0.5);
        assert!(out[7 * 2].abs() < 1e-6);
        assert!(out[9 * 2].abs() < 1e-6);
    }

    #[test]
    fn phones_route_keeps_stereo_main() {
        let mut master = vec![0.0f32; 4];
        let cue = vec![0.0f32; 4];
        master[0] = 1.0;
        master[1] = 0.0;
        let out = route_block(
            OutputRoute::MainAndPhones,
            &master,
            &cue,
            &SplitCueParams::default(),
        );
        assert!((out[0] - 1.0).abs() < 1e-5);
        assert!(out[1].abs() < 1e-5);
        assert!(out[2].abs() < 1e-5 && out[3].abs() < 1e-5);
        let (route, enabled, locked) = choose_route(
            DeviceProfile {
                output_count: 1,
                max_channels: 2,
            },
            Some(false),
        );
        assert_eq!(route, OutputRoute::SplitLr);
        assert!(enabled && locked);
        let (route, enabled, locked) = choose_route(
            DeviceProfile {
                output_count: 2,
                max_channels: 2,
            },
            None,
        );
        assert_eq!(route, OutputRoute::MainAndPhones);
        assert!(!enabled && !locked);
        let (route, _, locked) = choose_route(
            DeviceProfile {
                output_count: 1,
                max_channels: 4,
            },
            Some(true),
        );
        assert_eq!(route, OutputRoute::SplitLr);
        assert!(!locked);
    }

    #[test]
    fn keylock_holds_pitch_and_open_speed_does_not() {
        let sr = SAMPLE_RATE;
        let seconds = 1.0f32;
        let n = (sr as f32 * seconds) as usize;
        let mut tone = vec![0.0f32; n];
        for (index, sample) in tone.iter_mut().enumerate() {
            let t = index as f32 / sr as f32;
            *sample = (2.0 * std::f32::consts::PI * 440.0 * t).sin();
        }
        let locked = stretch_oneshot(&tone, 1.5, sr as usize / 2, true);
        let open = stretch_oneshot(&tone, 1.5, sr as usize / 2, false);
        let locked_hz = zero_cross_freq(&locked, sr);
        let open_hz = zero_cross_freq(&open, sr);
        assert!(
            (locked_hz - 440.0).abs() < 25.0,
            "keylock should stay near 440 Hz, got {locked_hz}"
        );
        assert!(
            (open_hz - 660.0).abs() < 25.0,
            "without keylock pitch should follow speed, got {open_hz}"
        );
    }

    #[test]
    fn click_track_bpm_and_key_of_a() {
        let sr = SAMPLE_RATE;
        let bpm = 120.0f32;
        let seconds = 4u32;
        let n = sr as usize * seconds as usize;
        let mut samples = vec![0.0f32; n];
        let interval = sr as f64 * 60.0 / bpm as f64;
        let mut at = 0.0f64;
        while at < n as f64 {
            let start = at as usize;
            for k in 0..180 {
                if start + k < n {
                    let env = 1.0 - k as f32 / 180.0;
                    let t = k as f32 / sr as f32;
                    samples[start + k] += env * (2.0 * std::f32::consts::PI * 1_000.0 * t).sin();
                }
            }
            at += interval;
        }
        let pcm = Pcm {
            sample_rate: sr,
            samples: samples.iter().flat_map(|s| [*s, *s]).collect(),
        };
        let analysis = analyze(&pcm, "hash");
        assert!((analysis.bpm - 120.0).abs() < 2.0, "bpm {}", analysis.bpm);
        assert!(!analysis.beat_grid.is_empty());
        assert!(!analysis.peaks.is_empty());
        assert!(analysis.peaks.iter().all(|v| v.is_finite()));
        let spacing = analysis.beat_grid[1] - analysis.beat_grid[0];
        assert!((spacing - 500.0).abs() < 20.0, "spacing {spacing}");

        let mut tone = vec![0.0f32; sr as usize];
        for (index, sample) in tone.iter_mut().enumerate() {
            let t = index as f32 / sr as f32;
            *sample = (2.0 * std::f32::consts::PI * 440.0 * t).sin();
        }
        let tone_pcm = Pcm {
            sample_rate: sr,
            samples: tone.iter().flat_map(|s| [*s, *s]).collect(),
        };
        let keyed = analyze(&tone_pcm, "tone");
        assert!(
            keyed.key_name.starts_with('A') || keyed.key == "11B" || keyed.key == "8A",
            "key {} {}",
            keyed.key,
            keyed.key_name
        );
    }

    #[test]
    fn low_eq_kill_removes_low_sine() {
        let mut split = BandSplit::default();
        let sr = SAMPLE_RATE as f32;
        let mut killed = 0.0f32;
        let mut open = 0.0f32;
        let mut high_kept = 0.0f32;
        let mut high_split = BandSplit::default();
        for i in 0..4_000 {
            let t = i as f32 / sr;
            let low = (2.0 * std::f32::consts::PI * 80.0 * t).sin();
            killed += split
                .process(low, eq_gain(0.0), eq_gain(0.5), eq_gain(0.5), sr)
                .abs();
            let high = (2.0 * std::f32::consts::PI * 3_000.0 * t).sin();
            high_kept += high_split
                .process(high, eq_gain(0.0), eq_gain(0.5), eq_gain(0.5), sr)
                .abs();
        }
        let mut unity = BandSplit::default();
        for i in 0..4_000 {
            let t = i as f32 / sr;
            let low = (2.0 * std::f32::consts::PI * 80.0 * t).sin();
            open += unity
                .process(low, eq_gain(0.5), eq_gain(0.5), eq_gain(0.5), sr)
                .abs();
        }
        assert!(killed < open * 0.2, "killed {killed} open {open}");
        assert!(high_kept > killed * 2.0, "high kept {high_kept}");
    }

    #[test]
    fn buffer_is_about_ten_milliseconds() {
        assert_eq!(BUFFER_FRAMES, 441);
        assert_eq!(BUFFER_MS, 10);
    }
}
