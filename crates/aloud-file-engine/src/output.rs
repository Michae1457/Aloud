//! Local speaker and headphone output for the file engine.
//!
//! The callback pulls already-routed blocks from the mixer. On one stereo
//! device the locked split-cue route is left = mono main, right = mono cue.
//! cpal (Apache-2.0) talks to the default device. A capture clock stands in
//! when tests have no hardware, and a failed open falls back to the null clock.
//!
//! cpal 0.16's CoreAudio `Stream` is not `Send`: it owns an
//! `AudioObjectPropertyListener` (`Box<dyn FnMut()>`), which is created and
//! removed on one thread. Axum's router state must be `Send + Sync`, and
//! `FileEngine` is that state, so the stream never leaves `aloud-file-output`.
//! The engine only keeps a stop gate and a join handle.

use crate::audio::{equal_power_mono, BUFFER_FRAMES, BUFFER_MS, SAMPLE_RATE};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{
    BufferSize, FromSample, SampleFormat, SampleRate, SizedSample, StreamConfig,
    SupportedBufferSize,
};
use std::panic::AssertUnwindSafe;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

pub const BACKEND_NULL: &str = "null";
pub const BACKEND_CAPTURE: &str = "capture";
const OPEN_TIMEOUT: Duration = Duration::from_millis(800);

/// Which clock owns playback. `Auto` is the product default.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AudioPreference {
    /// Open the default output device. If that fails, keep the null clock.
    #[default]
    Auto,
    /// Never touch a device. The 20 ms engine clock advances transport.
    Null,
    /// In-memory stereo (or route-width) clock for tests.
    Capture,
}

/// What the mixer returned for one device callback.
#[derive(Debug)]
pub(crate) enum Pull {
    /// Interleaved engine-rate frames, route channel count.
    Block(Vec<f32>),
    /// File layer is paused or not current. Write silence and drop stale tail.
    Idle,
    /// The engine lock is busy. Write silence and keep resampler state.
    Busy,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OutputInfo {
    pub backend: String,
    pub route_channels: u16,
    pub device_channels: u16,
    pub sample_rate: u32,
}

enum ResampleOut {
    Audio(Vec<f32>),
    Idle,
    Busy,
}

/// Fractional reader so a device that is not 44.1 kHz still consumes the
/// engine clock at the right rate.
#[derive(Debug)]
pub(crate) struct ClockResampler {
    phase: f64,
    buf: Vec<f32>,
    channels: usize,
}

impl ClockResampler {
    pub(crate) fn new(channels: usize) -> Self {
        Self {
            phase: 0.0,
            buf: Vec::new(),
            channels: channels.max(1),
        }
    }

    pub(crate) fn reset(&mut self) {
        self.phase = 0.0;
        self.buf.clear();
    }

    fn render(
        &mut self,
        dst_frames: usize,
        dst_channels: usize,
        dst_rate: u32,
        src_channels: usize,
        mut pull: impl FnMut(usize) -> Pull,
    ) -> ResampleOut {
        let src_channels = src_channels.max(1);
        if self.channels != src_channels {
            self.reset();
            self.channels = src_channels;
        }
        if dst_rate == 0 || dst_frames == 0 {
            return ResampleOut::Idle;
        }
        let step = SAMPLE_RATE as f64 / dst_rate as f64;
        let end = self.phase + dst_frames as f64 * step;
        let need = end.ceil() as usize + 1;
        let have = self.buf.len() / src_channels;
        if need > have {
            let ask = need - have;
            match pull(ask) {
                Pull::Block(mut more) => {
                    let expect = ask * src_channels;
                    more.resize(expect, 0.0);
                    self.buf.extend_from_slice(&more[..expect]);
                }
                Pull::Idle => {
                    self.reset();
                    return ResampleOut::Idle;
                }
                Pull::Busy => return ResampleOut::Busy,
            }
        }
        let mut engine = vec![0.0f32; dst_frames * src_channels];
        for frame in 0..dst_frames {
            let pos = self.phase;
            let i0 = pos.floor() as usize;
            let frac = (pos - i0 as f64) as f32;
            let i1 = i0 + 1;
            for channel in 0..src_channels {
                let a = frame_sample(&self.buf, src_channels, i0, channel);
                let b = frame_sample(&self.buf, src_channels, i1, channel);
                engine[frame * src_channels + channel] = a + (b - a) * frac;
            }
            self.phase += step;
        }
        let drop_frames = self.phase.floor() as usize;
        let drop = drop_frames.saturating_mul(src_channels).min(self.buf.len());
        if drop > 0 {
            self.buf.drain(..drop);
            self.phase -= drop_frames as f64;
        }
        let mut dst = vec![0.0f32; dst_frames * dst_channels.max(1)];
        map_channels(&engine, src_channels, &mut dst, dst_channels.max(1));
        ResampleOut::Audio(dst)
    }
}

fn frame_sample(buf: &[f32], channels: usize, frame: usize, channel: usize) -> f32 {
    buf.get(frame * channels + channel).copied().unwrap_or(0.0)
}

/// Copy engine blocks onto the device buffer.
///
/// A 4-channel phones mix on a stereo device folds to the locked split:
/// left is mono main, right is mono cue. A wider device keeps left/right
/// and leaves the extra channels silent.
pub(crate) fn map_channels(src: &[f32], src_channels: usize, dst: &mut [f32], dst_channels: usize) {
    if src_channels == 0 || dst_channels == 0 {
        dst.fill(0.0);
        return;
    }
    let frames = dst.len() / dst_channels;
    for frame in 0..frames {
        let from = frame * src_channels;
        let to = frame * dst_channels;
        if src_channels == 2 && dst_channels == 2 {
            dst[to] = src.get(from).copied().unwrap_or(0.0);
            dst[to + 1] = src.get(from + 1).copied().unwrap_or(0.0);
        } else if src_channels == 4 && dst_channels == 2 {
            let main_l = src.get(from).copied().unwrap_or(0.0);
            let main_r = src.get(from + 1).copied().unwrap_or(0.0);
            let cue_l = src.get(from + 2).copied().unwrap_or(0.0);
            let cue_r = src.get(from + 3).copied().unwrap_or(0.0);
            dst[to] = equal_power_mono(main_l, main_r);
            dst[to + 1] = equal_power_mono(cue_l, cue_r);
        } else if src_channels == 2 && dst_channels > 2 {
            dst[to] = src.get(from).copied().unwrap_or(0.0);
            dst[to + 1] = src.get(from + 1).copied().unwrap_or(0.0);
            for extra in 2..dst_channels {
                dst[to + extra] = 0.0;
            }
        } else {
            for channel in 0..dst_channels {
                dst[to + channel] = if channel < src_channels {
                    src.get(from + channel).copied().unwrap_or(0.0)
                } else {
                    0.0
                };
            }
        }
    }
}

pub(crate) fn write_device_buffer(
    dst: &mut [f32],
    device_channels: usize,
    device_rate: u32,
    src_channels: usize,
    resampler: &mut ClockResampler,
    pull: &mut dyn FnMut(usize) -> Pull,
) {
    dst.fill(0.0);
    let device_channels = device_channels.max(1);
    let src_channels = src_channels.max(1);
    let frames = dst.len() / device_channels;
    if frames == 0 {
        return;
    }
    if device_rate == SAMPLE_RATE || device_rate == 0 {
        match pull(frames) {
            Pull::Block(src) => map_channels(&src, src_channels, dst, device_channels),
            Pull::Idle => resampler.reset(),
            Pull::Busy => {}
        }
        return;
    }
    match resampler.render(frames, device_channels, device_rate, src_channels, pull) {
        ResampleOut::Audio(buf) => {
            let n = buf.len().min(dst.len());
            dst[..n].copy_from_slice(&buf[..n]);
        }
        ResampleOut::Idle => resampler.reset(),
        ResampleOut::Busy => {}
    }
}

struct CaptureRun {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

/// Wakes the audio thread so it can drop the cpal stream on that same thread.
#[derive(Debug)]
struct StopGate {
    stopped: Mutex<bool>,
    cv: Condvar,
}

impl StopGate {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            stopped: Mutex::new(false),
            cv: Condvar::new(),
        })
    }

    fn signal(&self) {
        let mut stopped = self.stopped.lock().unwrap_or_else(|err| err.into_inner());
        *stopped = true;
        self.cv.notify_one();
    }

    fn wait(&self) {
        let mut stopped = self.stopped.lock().unwrap_or_else(|err| err.into_inner());
        while !*stopped {
            stopped = self.cv.wait(stopped).unwrap_or_else(|err| err.into_inner());
        }
    }
}

/// Join handle for the thread that owns the real output stream.
///
/// The handle is `Send`. The stream is not, and it is not stored here.
#[derive(Debug)]
struct DeviceOwner {
    gate: Arc<StopGate>,
    thread: Option<JoinHandle<()>>,
}

impl DeviceOwner {
    fn shutdown(&mut self) {
        self.gate.signal();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for DeviceOwner {
    fn drop(&mut self) {
        self.shutdown();
    }
}

struct OpenReport {
    backend: String,
    device_channels: u16,
    sample_rate: u32,
}

pub(crate) struct OutputSlot {
    device: Option<DeviceOwner>,
    capture: Option<CaptureRun>,
    samples: Arc<Mutex<Vec<f32>>>,
    backend: String,
    route_channels: u16,
    device_channels: u16,
    sample_rate: u32,
    open: bool,
}

/// `OutputSlot` lives inside `FileEngine`. It must stay `Send` on macOS, where
/// `cpal::Stream` is not.
#[allow(dead_code)]
fn assert_output_slot_send() {
    fn assert<T: Send>() {}
    assert::<OutputSlot>();
}

impl OutputSlot {
    pub(crate) fn closed() -> Self {
        Self {
            device: None,
            capture: None,
            samples: Arc::new(Mutex::new(Vec::new())),
            backend: BACKEND_NULL.into(),
            route_channels: 0,
            device_channels: 0,
            sample_rate: 0,
            open: false,
        }
    }

    pub(crate) fn is_open(&self) -> bool {
        self.open
    }

    pub(crate) fn info(&self) -> OutputInfo {
        OutputInfo {
            backend: self.backend.clone(),
            route_channels: self.route_channels,
            device_channels: self.device_channels,
            sample_rate: self.sample_rate,
        }
    }

    pub(crate) fn stop(&mut self) {
        self.open = false;
        self.backend = BACKEND_NULL.into();
        self.route_channels = 0;
        self.device_channels = 0;
        self.sample_rate = 0;
        if let Some(mut device) = self.device.take() {
            device.shutdown();
        }
        if let Some(capture) = self.capture.take() {
            capture.stop.store(true, Ordering::Release);
            if let Some(thread) = capture.thread {
                let _ = thread.join();
            }
        }
    }

    pub(crate) fn copy_samples(&self) -> Vec<f32> {
        self.samples
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .clone()
    }

    pub(crate) fn clear_samples(&self) {
        self.samples
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .clear();
    }

    pub(crate) fn open_device<F>(&mut self, route_channels: u16, pull: F) -> Result<(), String>
    where
        F: FnMut(usize) -> Pull + Send + 'static,
    {
        self.stop();
        let accept = Arc::new(AtomicBool::new(false));
        let accept_worker = Arc::clone(&accept);
        let (report, owner) = keep_on_thread("aloud-file-output", OPEN_TIMEOUT, move || {
            build_default_device(route_channels, pull, accept_worker)
        })?;
        // Callbacks stay idle until this store. Timeout returns above, with the
        // flag still clear, so that worker never pulls from the engine.
        accept.store(true, Ordering::Release);
        tracing::info!(
            "本机输出已打开：{}，{} Hz，{} 声道",
            report.backend,
            report.sample_rate,
            report.device_channels
        );
        self.backend = report.backend;
        self.route_channels = route_channels;
        self.device_channels = report.device_channels;
        self.sample_rate = report.sample_rate;
        self.device = Some(owner);
        self.open = true;
        Ok(())
    }

    pub(crate) fn open_capture<F>(
        &mut self,
        route_channels: usize,
        mut pull: F,
    ) -> Result<(), String>
    where
        F: FnMut(usize) -> Pull + Send + 'static,
    {
        self.stop();
        let channels = route_channels.max(1);
        self.clear_samples();
        let stop = Arc::new(AtomicBool::new(false));
        let samples = Arc::clone(&self.samples);
        let stop_flag = Arc::clone(&stop);
        let thread = thread::Builder::new()
            .name("aloud-file-capture".into())
            .spawn(move || capture_loop(stop_flag, samples, channels, &mut pull))
            .map_err(|err| format!("试听线程没有起来：{err}"))?;
        self.capture = Some(CaptureRun {
            stop,
            thread: Some(thread),
        });
        self.backend = BACKEND_CAPTURE.into();
        self.route_channels = channels as u16;
        self.device_channels = channels as u16;
        self.sample_rate = SAMPLE_RATE;
        self.open = true;
        Ok(())
    }
}

impl Drop for OutputSlot {
    fn drop(&mut self) {
        self.stop();
    }
}

fn capture_loop(
    stop: Arc<AtomicBool>,
    samples: Arc<Mutex<Vec<f32>>>,
    channels: usize,
    pull: &mut dyn FnMut(usize) -> Pull,
) {
    let mut resampler = ClockResampler::new(channels);
    while !stop.load(Ordering::Acquire) {
        let mut block = vec![0.0f32; BUFFER_FRAMES * channels];
        write_device_buffer(
            &mut block,
            channels,
            SAMPLE_RATE,
            channels,
            &mut resampler,
            pull,
        );
        let mut buf = samples.lock().unwrap_or_else(|err| err.into_inner());
        buf.extend_from_slice(&block);
        let cap = SAMPLE_RATE as usize * channels * 30;
        if buf.len() > cap {
            let drop_n = buf.len() - cap;
            buf.drain(..drop_n);
        }
        drop(buf);
        thread::sleep(Duration::from_millis(BUFFER_MS as u64));
    }
}

struct ChosenConfig {
    config: StreamConfig,
    format: SampleFormat,
}

/// Run `build` on a fresh thread and leave `T` there until the owner is shut down.
///
/// `T` has no `Send` bound. That is the macOS fix: `cpal::Stream` is created,
/// played, and dropped on this thread, and only the `Send` report is returned.
fn keep_on_thread<T, R, B>(
    name: &str,
    timeout: Duration,
    build: B,
) -> Result<(R, DeviceOwner), String>
where
    T: 'static,
    R: Send + 'static,
    B: FnOnce() -> Result<(T, R), String> + Send + 'static,
{
    let gate = StopGate::new();
    let gate_worker = Arc::clone(&gate);
    let (tx, rx) = mpsc::channel();
    let thread = thread::Builder::new()
        .name(name.into())
        .spawn(move || {
            let built = std::panic::catch_unwind(AssertUnwindSafe(build));
            match built {
                Ok(Ok((hold, report))) => {
                    if tx.send(Ok(report)).is_err() {
                        drop(hold);
                        return;
                    }
                    gate_worker.wait();
                    drop(hold);
                }
                Ok(Err(err)) => {
                    let _ = tx.send(Err(err));
                }
                Err(_) => {
                    let _ = tx.send(Err("打开输出设备时出错".into()));
                }
            }
        })
        .map_err(|err| format!("输出设备线程没有起来：{err}"))?;
    match rx.recv_timeout(timeout) {
        Ok(Ok(report)) => Ok((
            report,
            DeviceOwner {
                gate,
                thread: Some(thread),
            },
        )),
        Ok(Err(err)) => {
            let _ = thread.join();
            Err(err)
        }
        Err(mpsc::RecvTimeoutError::Timeout) => {
            // Detach. A stuck CoreAudio open must not pin the engine. If the
            // worker finishes later, the signal makes it drop the stream on
            // this same thread instead of handing it back.
            gate.signal();
            drop(thread);
            Err("打开输出设备超时".into())
        }
        Err(mpsc::RecvTimeoutError::Disconnected) => {
            let _ = thread.join();
            Err("打开输出设备时出错".into())
        }
    }
}

fn build_default_device<F>(
    route_channels: u16,
    pull: F,
    accept: Arc<AtomicBool>,
) -> Result<(cpal::Stream, OpenReport), String>
where
    F: FnMut(usize) -> Pull + Send + 'static,
{
    let host = cpal::default_host();
    let device = host
        .default_output_device()
        .ok_or_else(|| "没有默认输出设备".to_string())?;
    let backend = backend_label(&device);
    let chosen = choose_config(&device, route_channels.max(1))?;
    let src_channels = route_channels.max(1) as usize;
    let device_channels = chosen.config.channels as usize;
    let device_rate = chosen.config.sample_rate.0;
    let flag = Arc::clone(&accept);
    let mut user_pull = pull;
    let wrapped = move |frames: usize| {
        if !flag.load(Ordering::Acquire) {
            Pull::Idle
        } else {
            user_pull(frames)
        }
    };
    let pull = Arc::new(Mutex::new(wrapped));
    let stream = match build_stream(
        chosen.format,
        &device,
        &chosen.config,
        src_channels,
        device_channels,
        device_rate,
        &pull,
    ) {
        Ok(stream) => stream,
        Err(first) if !matches!(chosen.config.buffer_size, BufferSize::Default) => {
            let mut fallback = chosen.config.clone();
            fallback.buffer_size = BufferSize::Default;
            build_stream(
                chosen.format,
                &device,
                &fallback,
                src_channels,
                device_channels,
                device_rate,
                &pull,
            )
            .map_err(|second| format!("{first}；{second}"))?
        }
        Err(err) => return Err(err),
    };
    stream
        .play()
        .map_err(|err| format!("输出设备无法开始：{err}"))?;
    Ok((
        stream,
        OpenReport {
            backend,
            device_channels: device_channels as u16,
            sample_rate: device_rate,
        },
    ))
}

fn backend_label(device: &cpal::Device) -> String {
    match device.name() {
        Ok(name) => {
            let name = name.replace(['\n', '\r'], " ");
            let name = name.trim();
            if name.is_empty() {
                "cpal".to_string()
            } else {
                format!("cpal:{name}")
            }
        }
        Err(_) => "cpal".to_string(),
    }
}

fn choose_config(device: &cpal::Device, want_channels: u16) -> Result<ChosenConfig, String> {
    let ranges: Vec<_> = device
        .supported_output_configs()
        .map_err(|err| format!("读不到输出格式：{err}"))?
        .collect();
    if ranges.is_empty() {
        return Err("没有可用的输出格式".into());
    }
    let channels = if ranges.iter().any(|range| range.channels() == want_channels) {
        want_channels
    } else if ranges.iter().any(|range| range.channels() == 2) {
        2
    } else {
        ranges
            .iter()
            .map(|range| range.channels())
            .min()
            .unwrap_or(2)
    };
    let mut best = None;
    for range in ranges {
        if range.channels() != channels {
            continue;
        }
        let replace = best
            .as_ref()
            .map(|current: &cpal::SupportedStreamConfigRange| {
                format_rank(range.sample_format()) < format_rank(current.sample_format())
            })
            .unwrap_or(true);
        if replace {
            best = Some(range);
        }
    }
    let range = best.ok_or("没有匹配的声道格式")?;
    let min = range.min_sample_rate().0;
    let max = range.max_sample_rate().0;
    let rate = if (min..=max).contains(&SAMPLE_RATE) {
        SAMPLE_RATE
    } else if SAMPLE_RATE < min {
        min
    } else {
        max
    };
    let buffer_size = match *range.buffer_size() {
        SupportedBufferSize::Range { min, max }
            if min <= BUFFER_FRAMES as u32 && (BUFFER_FRAMES as u32) <= max =>
        {
            BufferSize::Fixed(BUFFER_FRAMES as u32)
        }
        _ => BufferSize::Default,
    };
    Ok(ChosenConfig {
        config: StreamConfig {
            channels,
            sample_rate: SampleRate(rate),
            buffer_size,
        },
        format: range.sample_format(),
    })
}

fn format_rank(format: SampleFormat) -> u8 {
    match format {
        SampleFormat::F32 => 0,
        SampleFormat::I16 => 1,
        SampleFormat::F64 => 2,
        SampleFormat::U16 => 3,
        SampleFormat::I32 => 4,
        _ => 9,
    }
}

fn build_stream<F>(
    format: SampleFormat,
    device: &cpal::Device,
    config: &StreamConfig,
    src_channels: usize,
    device_channels: usize,
    device_rate: u32,
    pull: &Arc<Mutex<F>>,
) -> Result<cpal::Stream, String>
where
    F: FnMut(usize) -> Pull + Send + 'static,
{
    match format {
        SampleFormat::F32 => build_typed::<f32, F>(
            device,
            config,
            src_channels,
            device_channels,
            device_rate,
            pull,
        ),
        SampleFormat::I16 => build_typed::<i16, F>(
            device,
            config,
            src_channels,
            device_channels,
            device_rate,
            pull,
        ),
        SampleFormat::U16 => build_typed::<u16, F>(
            device,
            config,
            src_channels,
            device_channels,
            device_rate,
            pull,
        ),
        SampleFormat::F64 => build_typed::<f64, F>(
            device,
            config,
            src_channels,
            device_channels,
            device_rate,
            pull,
        ),
        SampleFormat::I32 => build_typed::<i32, F>(
            device,
            config,
            src_channels,
            device_channels,
            device_rate,
            pull,
        ),
        other => Err(format!("不支持的采样格式 {other:?}")),
    }
}

fn build_typed<T, F>(
    device: &cpal::Device,
    config: &StreamConfig,
    src_channels: usize,
    device_channels: usize,
    device_rate: u32,
    pull: &Arc<Mutex<F>>,
) -> Result<cpal::Stream, String>
where
    T: SizedSample + FromSample<f32>,
    F: FnMut(usize) -> Pull + Send + 'static,
{
    let pull = Arc::clone(pull);
    let mut resampler = ClockResampler::new(src_channels);
    let mut scratch = Vec::<f32>::new();
    device
        .build_output_stream(
            config,
            move |data: &mut [T], _| {
                scratch.resize(data.len(), 0.0);
                let mut pull = pull.lock().unwrap_or_else(|err| err.into_inner());
                write_device_buffer(
                    &mut scratch,
                    device_channels,
                    device_rate,
                    src_channels,
                    &mut resampler,
                    &mut *pull,
                );
                for (dst, src) in data.iter_mut().zip(scratch.iter()) {
                    *dst = T::from_sample(*src);
                }
            },
            |err| tracing::warn!("本机输出中断：{err}"),
            None,
        )
        .map_err(|err| err.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{mpsc, Arc};
    use std::thread;
    use std::time::Duration;

    #[test]
    fn stereo_map_keeps_left_main_and_right_cue() {
        let src = [0.5f32, -0.25, 0.0, 0.0];
        let mut dst = vec![0.0f32; 4];
        map_channels(&src, 2, &mut dst, 2);
        assert_eq!(dst, src);
    }

    #[test]
    fn phones_fold_onto_stereo_is_split_cue() {
        let src = [1.0f32, 0.0, 0.0, 1.0];
        let mut dst = [0.0f32; 2];
        map_channels(&src, 4, &mut dst, 2);
        let expect = std::f32::consts::FRAC_1_SQRT_2;
        assert!((dst[0] - expect).abs() < 1e-5, "left {}", dst[0]);
        assert!((dst[1] - expect).abs() < 1e-5, "right {}", dst[1]);
    }

    #[test]
    fn wider_device_keeps_split_on_the_first_pair() {
        let src = [0.2f32, 0.8];
        let mut dst = [1.0f32; 4];
        map_channels(&src, 2, &mut dst, 4);
        assert!((dst[0] - 0.2).abs() < 1e-6);
        assert!((dst[1] - 0.8).abs() < 1e-6);
        assert_eq!(dst[2], 0.0);
        assert_eq!(dst[3], 0.0);
    }

    #[test]
    fn resampler_decimates_without_dragging_the_clock() {
        let mut resampler = ClockResampler::new(1);
        let mut pulled = 0usize;
        let out = resampler.render(3, 1, SAMPLE_RATE / 2, 1, |frames| {
            pulled += frames;
            Pull::Block((0..frames).map(|index| index as f32).collect())
        });
        match out {
            ResampleOut::Audio(buf) => {
                assert_eq!(buf.len(), 3);
                assert!((buf[0] - 0.0).abs() < 1e-4, "{}", buf[0]);
                assert!((buf[1] - 2.0).abs() < 1e-4, "{}", buf[1]);
                assert!((buf[2] - 4.0).abs() < 1e-4, "{}", buf[2]);
            }
            ResampleOut::Idle | ResampleOut::Busy => panic!("expected samples"),
        }
        // 3 dest frames at half rate read source positions 0, 2, 4 and keep one tail frame.
        assert_eq!(pulled, 7, "pull {pulled}");
    }

    #[test]
    fn idle_pull_writes_silence() {
        let mut resampler = ClockResampler::new(2);
        let mut dst = [0.4f32; 4];
        write_device_buffer(&mut dst, 2, SAMPLE_RATE, 2, &mut resampler, &mut |_| {
            Pull::Idle
        });
        assert!(dst.iter().all(|sample| *sample == 0.0));
    }

    /// Stand-in for cpal 0.16's CoreAudio stream: `*mut ()` is `!Send` and `!Sync`.
    struct LocalStream {
        _unsend: *mut (),
        dropped: Option<mpsc::Sender<thread::ThreadId>>,
    }

    impl LocalStream {
        fn new(dropped: mpsc::Sender<thread::ThreadId>) -> Self {
            Self {
                _unsend: std::ptr::null_mut(),
                dropped: Some(dropped),
            }
        }
    }

    impl Drop for LocalStream {
        fn drop(&mut self) {
            if let Some(tx) = self.dropped.take() {
                let _ = tx.send(thread::current().id());
            }
        }
    }

    #[test]
    fn output_slot_and_file_engine_stay_send() {
        assert_output_slot_send();
        fn assert_send_sync<T: Send + Sync>() {}
        assert_send_sync::<crate::engine::FileEngine>();
        assert_send_sync::<Arc<crate::engine::FileEngine>>();
        let slot = OutputSlot::closed();
        thread::spawn(move || {
            assert!(!slot.is_open());
            assert_eq!(slot.info().backend, BACKEND_NULL);
        })
        .join()
        .unwrap();
    }

    #[test]
    fn non_send_stream_stays_on_the_audio_thread() {
        let (dropped_tx, dropped_rx) = mpsc::channel();
        let (report, owner) =
            keep_on_thread("aloud-file-output", Duration::from_secs(2), move || {
                let origin = thread::current().id();
                Ok((LocalStream::new(dropped_tx), origin))
            })
            .unwrap();
        assert_ne!(report, thread::current().id());
        // The join handle moves to another thread. The stream value cannot.
        thread::spawn(move || drop(owner)).join().unwrap();
        let dropped_on = dropped_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(dropped_on, report);
    }

    #[test]
    fn timed_out_open_still_drops_the_stream_on_its_thread() {
        let (dropped_tx, dropped_rx) = mpsc::channel();
        let release = Arc::new(AtomicBool::new(false));
        let release_worker = Arc::clone(&release);
        let err = keep_on_thread::<LocalStream, (), _>(
            "aloud-file-output",
            Duration::from_millis(80),
            move || {
                while !release_worker.load(Ordering::Acquire) {
                    thread::sleep(Duration::from_millis(5));
                }
                Ok((LocalStream::new(dropped_tx), ()))
            },
        )
        .unwrap_err();
        assert_eq!(err, "打开输出设备超时");
        release.store(true, Ordering::Release);
        let dropped_on = dropped_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_ne!(dropped_on, thread::current().id());
    }

    #[test]
    fn failed_open_returns_the_device_error() {
        let err = keep_on_thread::<LocalStream, (), _>(
            "aloud-file-output",
            Duration::from_secs(2),
            || Err("没有默认输出设备".into()),
        )
        .unwrap_err();
        assert_eq!(err, "没有默认输出设备");
    }

    #[test]
    fn panicked_open_is_reported_to_the_caller() {
        let err = keep_on_thread::<(), (), _>("aloud-file-output", Duration::from_secs(2), || {
            panic!("coreaudio");
        })
        .unwrap_err();
        assert_eq!(err, "打开输出设备时出错");
    }

    #[test]
    fn capture_stop_joins_and_clears_the_slot() {
        let mut slot = OutputSlot::closed();
        slot.open_capture(2, |_| Pull::Idle).unwrap();
        assert!(slot.is_open());
        assert_eq!(slot.info().backend, BACKEND_CAPTURE);
        slot.stop();
        assert!(!slot.is_open());
        assert_eq!(slot.info().backend, BACKEND_NULL);
        assert_eq!(slot.info().sample_rate, 0);
    }
}
