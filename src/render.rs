//! 离线渲染：把工程按时间线混合成 WAV（原生）或 MP3（通过 ffmpeg）。
//!
//! 与 GUI 的实时引擎共享同一套 MIDI 时间语义：每个 scene 的事件已是相对秒，
//! 叠加上 scene 的 `start` 后按时间排序。渲染不打开任何音频设备。

mod mp3;
mod synth;
#[cfg(test)]
mod tests;

use crate::midi::{self, NoteEvent, TimedEvent};
use crate::project::{self, ProjectLock};
use std::path::{Path, PathBuf};
use std::time::Duration;

use mp3::render_mp3;
use synth::render_to_wav;

pub const DEFAULT_SAMPLE_RATE: u32 = 44_100;
pub const DEFAULT_TAIL_SECONDS: f64 = 2.0;

const MAX_BLOCK: usize = 1024;
const LOCK_TIMEOUT: Duration = Duration::from_secs(5);

/// FluidSynth 的全局驱动注册不是线程安全的，串行化整个导出可避免并发初始化。
static EXPORT_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioFormat {
    Wav,
    Mp3,
}

impl AudioFormat {
    pub fn extension(&self) -> &'static str {
        match self {
            Self::Wav => "wav",
            Self::Mp3 => "mp3",
        }
    }

    pub fn from_extension(extension: &str) -> Option<Self> {
        let extension = extension.strip_prefix('.').unwrap_or(extension);
        match extension.to_ascii_lowercase().as_str() {
            "wav" => Some(Self::Wav),
            "mp3" => Some(Self::Mp3),
            _ => None,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Wav => "WAV",
            Self::Mp3 => "MP3",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ExportOptions {
    pub output: PathBuf,
    pub format: AudioFormat,
    pub start: f64,
    pub end: Option<f64>,
    pub sample_rate: u32,
    pub tail_seconds: f64,
}

#[derive(Debug, Clone)]
pub struct RenderReport {
    pub output: PathBuf,
    pub format: AudioFormat,
    pub start: f64,
    pub end: f64,
    pub duration: f64,
    pub sample_rate: u32,
    pub frames: u64,
    pub bytes: u64,
}

/// 导出工程。先在锁内做一致快照（读工程 + 解析全部 MIDI），再释放锁渲染。
pub fn export_project(
    project_path: &Path,
    options: &ExportOptions,
) -> Result<RenderReport, String> {
    validate_options(options)?;

    let _guard = EXPORT_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let snapshot = snapshot(project_path)?;

    let timeline_end = timeline_end(&snapshot);
    if snapshot.scenes.is_empty() || timeline_end <= 0.0 {
        return Err("工程没有可导出的内容".to_owned());
    }

    let end = options.end.unwrap_or(timeline_end);
    if end <= options.start {
        return Err("导出结束时间必须大于开始时间".to_owned());
    }
    if !snapshot.soundfont.exists() {
        return Err(format!("SoundFont 不存在: {}", snapshot.soundfont.display()));
    }

    let musical_seconds = end - options.start;
    let sample_rate_f = f64::from(options.sample_rate);
    let musical_frames = (musical_seconds * sample_rate_f).round().max(0.0) as u64;
    let total_frames =
        ((musical_seconds + options.tail_seconds) * sample_rate_f).round().max(0.0) as u64;
    let tail_frames = total_frames.saturating_sub(musical_frames);

    let events = build_events(&snapshot);
    let plan = Plan {
        start: options.start,
        end,
        sample_rate: options.sample_rate,
        musical_frames,
        tail_frames,
        soundfont: snapshot.soundfont,
        events,
        tracks: snapshot.tracks,
    };

    let frames = match options.format {
        AudioFormat::Wav => render_to_wav(&plan, &options.output)?,
        AudioFormat::Mp3 => render_mp3(&plan, options)?,
    };
    let bytes = file_len(&options.output)?;

    Ok(RenderReport {
        output: options.output.clone(),
        format: options.format,
        start: options.start,
        end,
        duration: musical_seconds + options.tail_seconds,
        sample_rate: options.sample_rate,
        frames,
        bytes,
    })
}

fn validate_options(options: &ExportOptions) -> Result<(), String> {
    if options.output.as_os_str().is_empty() {
        return Err("导出路径不能为空".to_owned());
    }
    if !options.start.is_finite() || options.start < 0.0 {
        return Err("导出开始时间必须是非负有限数".to_owned());
    }
    if let Some(end) = options.end {
        if !end.is_finite() || end <= options.start {
            return Err("导出结束时间必须大于开始时间".to_owned());
        }
    }
    if !(8000..=192_000).contains(&options.sample_rate) {
        return Err("采样率必须在 8000..=192000 之间".to_owned());
    }
    if !options.tail_seconds.is_finite() || options.tail_seconds < 0.0 {
        return Err("尾音时长必须是非负有限数".to_owned());
    }
    Ok(())
}

struct SceneData {
    track: usize,
    start: f64,
    duration_beats: f64,
    events: Vec<TimedEvent>,
}

#[derive(Clone)]
struct TrackSettings {
    program: u8,
    volume: f32,
    muted: bool,
    solo: bool,
    channel: u8,
}

struct Snapshot {
    soundfont: PathBuf,
    bpm: f64,
    scenes: Vec<SceneData>,
    tracks: Vec<TrackSettings>,
}

fn transport_bpm(bpm: f64) -> f64 {
    if bpm.is_finite() && bpm > 0.0 {
        bpm
    } else {
        project::DEFAULT_BPM
    }
}

fn scene_duration_seconds(duration_beats: f64, bpm: f64) -> f64 {
    duration_beats * 60.0 / transport_bpm(bpm)
}

fn timeline_end(snapshot: &Snapshot) -> f64 {
    snapshot
        .scenes
        .iter()
        .map(|scene| scene.start + scene_duration_seconds(scene.duration_beats, snapshot.bpm))
        .fold(f64::NEG_INFINITY, f64::max)
}

fn snapshot(project_path: &Path) -> Result<Snapshot, String> {
    let lock = ProjectLock::acquire_timeout(project_path, LOCK_TIMEOUT)
        .map_err(|error| format!("锁定工程失败: {error}"))?;
    let project = project::load(project_path)?;
    let soundfont = project::resolve(project_path, &project.soundfont);
    let bpm = transport_bpm(project.bpm);
    let tracks = project
        .tracks
        .iter()
        .enumerate()
        .map(|(index, track)| TrackSettings {
            program: track.program,
            volume: track.volume,
            muted: track.muted,
            solo: track.solo,
            channel: track.effective_channel(index),
        })
        .collect();

    let mut scenes = Vec::new();
    for (track_index, track) in project.tracks.iter().enumerate() {
        for scene in &track.scenes {
            if scene.file.is_empty() {
                continue;
            }
            let path = project::resolve(project_path, &scene.file);
            let parsed = midi::parse_file(&path)?;
            scenes.push(SceneData {
                track: track_index,
                start: f64::from(scene.start),
                duration_beats: parsed.duration_beats,
                events: parsed.events,
            });
        }
    }
    drop(lock);

    Ok(Snapshot {
        soundfont,
        bpm,
        scenes,
        tracks,
    })
}

struct Scheduled {
    time: f64,
    track: usize,
    event: NoteEvent,
}

fn track_audible(tracks: &[TrackSettings], index: usize) -> bool {
    let Some(track) = tracks.get(index) else {
        return false;
    };
    let any_solo = tracks.iter().any(|track| track.solo);
    !track.muted && (!any_solo || track.solo)
}

fn build_events(snapshot: &Snapshot) -> Vec<Scheduled> {
    let seconds_per_beat = 60.0 / transport_bpm(snapshot.bpm);
    let mut events = Vec::new();
    for scene in &snapshot.scenes {
        if !track_audible(&snapshot.tracks, scene.track) {
            continue;
        }
        for timed in &scene.events {
            events.push(Scheduled {
                time: scene.start + timed.beat * seconds_per_beat,
                track: scene.track,
                event: timed.event.clone(),
            });
        }
    }
    events.sort_by(|left, right| left.time.total_cmp(&right.time));
    events
}

struct Plan {
    start: f64,
    end: f64,
    sample_rate: u32,
    musical_frames: u64,
    tail_frames: u64,
    soundfont: PathBuf,
    events: Vec<Scheduled>,
    tracks: Vec<TrackSettings>,
}

fn file_len(path: &Path) -> Result<u64, String> {
    std::fs::metadata(path)
        .map(|metadata| metadata.len())
        .map_err(|error| format!("读取 {} 失败: {error}", path.display()))
}
