mod editor;
mod engine;
mod timeline;

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Vec2};
use editor::{EditorAction, EditorState};
use engine::{build_schedule, Engine, TrackState};
use mihray::midi::{self, ParsedMidi};
use mihray::project::{self, fingerprint, resolve, save, Fingerprint, Project, Scene, Track, MAX_TRACKS};
use mihray::render::{self, AudioFormat, ExportOptions};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::{Duration, Instant};

const ROW_HEIGHT: f32 = 44.0;
const RULER_HEIGHT: f32 = 28.0;
const GUTTER_WIDTH: f32 = 150.0;
const WATCH_INTERVAL: Duration = Duration::from_millis(100);
const PREVIEW_NOTE_SECONDS: f64 = 0.5;

const GM_NAMES: [&str; 128] = [
    "Piano", "Bright Piano", "Electric Grand", "Honky-tonk", "Electric Piano 1",
    "Electric Piano 2", "Harpsichord", "Clavi", "Celesta", "Glockenspiel", "Music Box",
    "Vibraphone", "Marimba", "Xylophone", "Tubular Bells", "Dulcimer", "Drawbar Organ",
    "Percussive Organ", "Rock Organ", "Church Organ", "Reed Organ", "Accordion", "Harmonica",
    "Tango Accordion", "Nylon Guitar", "Steel Guitar", "Jazz Guitar", "Clean Guitar",
    "Muted Guitar", "Overdriven Guitar", "Distortion Guitar", "Guitar Harmonics", "Acoustic Bass",
    "Finger Bass", "Pick Bass", "Fretless Bass", "Slap Bass 1", "Slap Bass 2", "Synth Bass 1",
    "Synth Bass 2", "Violin", "Viola", "Cello", "Contrabass", "Tremolo Strings", "Pizzicato Strings",
    "Harp", "Timpani", "Strings 1", "Strings 2", "Synth Strings 1", "Synth Strings 2",
    "Choir Aahs", "Voice Oohs", "Synth Choir", "Orchestra Hit", "Trumpet", "Trombone", "Tuba",
    "Muted Trumpet", "French Horn", "Brass Section", "Synth Brass 1", "Synth Brass 2",
    "Soprano Sax", "Alto Sax", "Tenor Sax", "Baritone Sax", "Oboe", "English Horn", "Bassoon",
    "Clarinet", "Piccolo", "Flute", "Recorder", "Pan Flute", "Bottle Blow", "Shakuhachi",
    "Whistle", "Ocarina", "Square Lead", "Saw Lead", "Calliope", "Chiff Lead", "Charang Lead",
    "Voice Lead", "Fifths Lead", "Bass + Lead", "New Age Pad", "Warm Pad", "Polysynth Pad",
    "Choir Pad", "Bowed Pad", "Metallic Pad", "Halo Pad", "Sweep Pad", "Rain FX", "Soundtrack FX",
    "Crystal FX", "Atmosphere FX", "Brightness FX", "Goblins FX", "Echoes FX", "Sci-Fi FX",
    "Sitar", "Banjo", "Shamisen", "Koto", "Kalimba", "Bagpipe", "Fiddle", "Shanai", "Tinkle Bell",
    "Agogo", "Steel Drums", "Woodblock", "Taiko Drum", "Melodic Tom", "Synth Drum", "Reverse Cymbal",
    "Guitar Fret Noise", "Breath Noise", "Seashore", "Bird Tweet", "Telephone Ring", "Helicopter",
    "Applause", "Gunshot",
];

const TRACK_COLORS: [Color32; 8] = [
    Color32::from_rgb(70, 130, 200),
    Color32::from_rgb(190, 110, 80),
    Color32::from_rgb(90, 165, 110),
    Color32::from_rgb(170, 100, 170),
    Color32::from_rgb(190, 160, 70),
    Color32::from_rgb(70, 165, 170),
    Color32::from_rgb(200, 100, 130),
    Color32::from_rgb(120, 130, 200),
];

const DRUM_KITS: [&str; 9] = [
    "Standard", "Room", "Power", "Electronic", "TR-808", "Jazz", "Brush", "Orchestra", "SFX",
];

/// MIDI 通道 10（0 基的通道号 9）使用 GM 打击乐组编号 0..=8。
fn drum_kit_name(program: u8) -> &'static str {
    DRUM_KITS.get(program as usize).copied().unwrap_or("Standard")
}

/// `channel` 是该轨道实际占用的 MIDI 通道（见 `Track::effective_channel`）。
fn program_label(channel: u8, program: u8) -> String {
    if channel == 9 {
        let p = if (program as usize) < DRUM_KITS.len() {
            program
        } else {
            0
        };
        format!("{} {}", p + 1, drum_kit_name(p))
    } else {
        let p = program.min(127);
        format!("{} {}", p + 1, GM_NAMES[p as usize])
    }
}

/// 打击通道只接受 GM 打击乐组 0..=8；其他通道使用完整 GM program 范围。
fn channel_program(channel: u8, program: u8) -> u8 {
    if channel == 9 {
        program.min(8)
    } else {
        program.min(127)
    }
}

fn main() -> eframe::Result<()> {
    let project_path = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("project.json"));
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1280.0, 720.0]),
        ..Default::default()
    };
    eframe::run_native(
        "mihray",
        options,
        Box::new(move |_| match DawApp::new(project_path.clone()) {
            Ok(app) => Ok(Box::new(app) as Box<dyn eframe::App>),
            Err(err) => {
                eprintln!("启动失败: {err}");
                Err(Box::<std::io::Error>::new(std::io::Error::other(err)))
            }
        }),
    )
}

struct DawApp {
    project_path: PathBuf,
    project: Project,
    base_project: Project,
    engine: Engine,
    midi: HashMap<PathBuf, ParsedMidi>,
    midi_fingerprints: HashMap<PathBuf, Option<Fingerprint>>,
    project_fingerprint: Option<Fingerprint>,
    soundfont_path: PathBuf,
    error: Option<String>,
    selected_track: usize,
    pixels_per_second: f32,
    last_watch: Instant,
    editor: Option<EditorState>,
    pending_external: bool,
    pending_editor_restore: Option<(bool, Vec<PathBuf>)>,
    fonts_installed: bool,
    export_path: String,
    export_format: AudioFormat,
    export_job: Option<mpsc::Receiver<Result<render::RenderReport, String>>>,
    export_status: Option<String>,
    export_failed: bool,
}

impl DawApp {
    fn new(project_path: PathBuf) -> Result<Self, String> {
        let project = if project_path.exists() {
            project::load(&project_path)?
        } else {
            let project = Project::default();
            save(&project_path, &project)?;
            project
        };
        let soundfont_path = resolve(&project_path, &project.soundfont);
        let engine = Engine::new(&soundfont_path, None)?;
        let mut app = Self {
            project_path,
            base_project: project.clone(),
            project,
            engine,
            midi: HashMap::new(),
            midi_fingerprints: HashMap::new(),
            project_fingerprint: None,
            soundfont_path,
            error: None,
            selected_track: 0,
            pixels_per_second: 60.0,
            last_watch: Instant::now(),
            editor: None,
            pending_external: false,
            pending_editor_restore: None,
            fonts_installed: false,
            export_path: "export.wav".to_owned(),
            export_format: AudioFormat::Wav,
            export_job: None,
            export_status: None,
            export_failed: false,
        };
        app.project_fingerprint = fingerprint(&app.project_path);
        app.reload_midi();
        app.apply_project();
        Ok(app)
    }

    fn track_states(&self) -> Vec<TrackState> {
        self.project
            .tracks
            .iter()
            .enumerate()
            .map(|(index, track)| {
                let channel = track.effective_channel(index);
                TrackState {
                    program: channel_program(channel, track.program),
                    volume: track.volume,
                    muted: track.muted,
                    solo: track.solo,
                    channel,
                }
            })
            .collect()
    }

    fn scene_path(&self, track_index: usize, scene_index: usize) -> Option<PathBuf> {
        let scene = self.project.tracks.get(track_index)?.scenes.get(scene_index)?;
        if scene.file.is_empty() {
            None
        } else {
            Some(resolve(&self.project_path, &scene.file))
        }
    }

    fn create_scene(&mut self, track_index: usize) -> Result<(), String> {
        let scene_index = self.project.tracks[track_index].scenes.len();
        let candidate = (0..1000)
            .map(|attempt| project::scene_file_name(track_index, scene_index, attempt))
            .find(|candidate| {
                !self
                    .project
                    .tracks
                    .iter()
                    .any(|track| track.scenes.iter().any(|scene| &scene.file == candidate))
                    && !resolve(&self.project_path, candidate).exists()
            })
            .ok_or_else(|| "无法为场景生成唯一文件名".to_owned())?;
        let abs = resolve(&self.project_path, &candidate);
        let midi_dir = project::project_dir(&self.project_path).join("midi");
        let default = ParsedMidi::default();
        let bpm = transport_bpm(self.project.bpm);
        let lock = match project::ProjectLock::acquire_timeout(
            &self.project_path,
            Duration::from_millis(500),
        ) {
            Ok(lock) => lock,
            Err(err) => {
                self.error = Some(err.clone());
                return Err(err);
            }
        };
        let write = fs::create_dir_all(&midi_dir)
            .map_err(|err| format!("创建 {} 失败: {err}", midi_dir.display()))
            .and_then(|()| midi::write_notes(&abs, &[], bpm, default.ppq));
        drop(lock);
        if let Err(err) = write {
            self.error = Some(err.clone());
            return Err(err);
        }
        let parsed = match midi::parse_file(&abs) {
            Ok(parsed) => parsed,
            Err(err) => {
                self.error = Some(err.clone());
                return Err(err);
            }
        };
        let fp = fingerprint(&abs);
        self.midi.insert(abs.clone(), parsed);
        self.midi_fingerprints.insert(abs, fp);
        self.project.tracks[track_index].scenes.push(Scene {
            name: format!("Scene {}", scene_index + 1),
            file: candidate,
            start: 0.0,
        });
        Ok(())
    }

    fn open_editor(&mut self, track_index: usize, scene_index: usize) {
        let Some(path) = self.scene_path(track_index, scene_index) else {
            self.error = Some("场景没有 MIDI 文件".to_owned());
            return;
        };
        let Some(parsed) = self.midi.get(&path).cloned() else {
            self.error = Some(format!("无法编辑 {}：MIDI 尚未加载", path.display()));
            return;
        };
        let (name, color) = {
            let track = &self.project.tracks[track_index];
            (
                format!("{} / {}", track.name, track.scenes[scene_index].name),
                TRACK_COLORS[track_index % TRACK_COLORS.len()],
            )
        };
        self.selected_track = track_index;
        self.error = None;
        self.pending_external = false;
        let project_bpm = transport_bpm(self.project.bpm);
        let mut editor = EditorState::new(
            track_index,
            scene_index,
            name,
            color,
            parsed.notes,
            project_bpm,
            parsed.ppq,
        );
        editor.set_source(path);
        self.editor = Some(editor);
    }

    fn save_editor(&mut self) {
        let Some(editor) = &self.editor else {
            return;
        };
        let (track_index, scene_index) = (editor.track, editor.scene);
        let Some(path) = self.scene_path(track_index, scene_index) else {
            self.error = Some("场景没有 MIDI 文件".to_owned());
            return;
        };
        let notes = editor.notes.clone();
        let bpm = transport_bpm(self.project.bpm);
        let ppq = editor.ppq;
        if self.editor.as_ref().and_then(|editor| editor.source()) != Some(path.as_path()) {
            self.editor = None;
            self.pending_external = false;
            self.error = Some("场景文件已改变，已关闭钢琴卷帘".to_owned());
            return;
        }
        let lock = match project::ProjectLock::acquire_timeout(
            &self.project_path,
            Duration::from_millis(500),
        ) {
            Ok(lock) => lock,
            Err(err) => {
                self.error = Some(err);
                return;
            }
        };
        let current = fingerprint(&path);
        let known = self.midi_fingerprints.get(&path).cloned().flatten();
        if known.is_some() && current != known {
            drop(lock);
            self.load_external_after_conflict(path, track_index, scene_index);
            return;
        }
        let result = midi::write_notes(&path, &notes, bpm, ppq);
        drop(lock);
        if let Err(err) = result {
            self.error = Some(err);
            return;
        }
        self.midi
            .insert(path.clone(), ParsedMidi::from_notes(notes, bpm, ppq));
        self.midi_fingerprints
            .insert(path.clone(), fingerprint(&path));
        self.error = None;
        self.apply_schedule();
    }

    /// 检测到外部已改写当前场景时：不覆盖磁盘，改为载入外部版本。
    /// 编辑器仍指向同一文件时把本次本地编辑记录为一次撤销快照。
    fn load_external_after_conflict(
        &mut self,
        path: PathBuf,
        track_index: usize,
        scene_index: usize,
    ) {
        match midi::parse_file(&path) {
            Ok(parsed) => {
                self.midi.insert(path.clone(), parsed.clone());
                self.midi_fingerprints
                    .insert(path.clone(), fingerprint(&path));
                if self.editor.as_ref().is_some_and(|editor| {
                    editor.track == track_index && editor.scene == scene_index
                }) {
                    if let Some(editor) = &mut self.editor {
                        editor.apply_external_notes(parsed.notes, parsed.bpm, parsed.ppq);
                    }
                }
                self.error =
                    Some("场景被外部修改，已载入外部版本（Ctrl+Z 可恢复你的编辑）".to_owned());
                self.apply_schedule();
            }
            Err(err) => self.error = Some(err),
        }
    }

    fn sync_editor_from_midi(&mut self, changed_paths: &[PathBuf]) {
        let Some((track_index, scene_index)) =
            self.editor.as_ref().map(|editor| (editor.track, editor.scene))
        else {
            return;
        };
        let Some(path) = self.scene_path(track_index, scene_index) else {
            return;
        };
        if self.editor.as_ref().is_some_and(|editor| editor.is_dragging()) {
            if changed_paths.iter().any(|changed| changed == &path) {
                self.pending_external = true;
            }
            return;
        }
        let Some(parsed) = self.midi.get(&path).cloned() else {
            return;
        };
        if let Some(editor) = &mut self.editor {
            editor.apply_external_notes(parsed.notes, parsed.bpm, parsed.ppq);
        }
    }

    fn restore_editor_after_project_reload(
        &mut self,
        midi_changed: bool,
        changed_paths: &[PathBuf],
    ) {
        if self
            .editor
            .as_ref()
            .is_some_and(|editor| editor.is_dragging())
        {
            self.pending_editor_restore = Some((midi_changed, changed_paths.to_vec()));
            return;
        }
        let Some((track_index, scene_index)) =
            self.editor.as_ref().map(|editor| (editor.track, editor.scene))
        else {
            return;
        };
        let Some(path) = self.scene_path(track_index, scene_index) else {
            self.editor = None;
            self.pending_external = false;
            return;
        };
        if self.editor.as_ref().and_then(|editor| editor.source()) != Some(path.as_path()) {
            self.editor = None;
            self.pending_external = false;
            return;
        }
        let Some(parsed) = self.midi.get(&path).cloned() else {
            self.editor = None;
            self.pending_external = false;
            return;
        };
        let (name, color) = {
            let track = &self.project.tracks[track_index];
            let scene = &track.scenes[scene_index];
            (
                format!("{} / {}", track.name, scene.name),
                TRACK_COLORS[track_index % TRACK_COLORS.len()],
            )
        };
        let mut set_pending = false;
        let project_bpm = transport_bpm(self.project.bpm);
        if let Some(editor) = &mut self.editor {
            editor.retarget(track_index, scene_index, name, color);
            editor.bpm = project_bpm;
            if midi_changed {
                if editor.is_dragging() {
                    if changed_paths.iter().any(|changed| changed == &path) {
                        set_pending = true;
                    }
                } else {
                    editor.apply_external_notes(parsed.notes, parsed.bpm, parsed.ppq);
                }
            }
        }
        if set_pending {
            self.pending_external = true;
        }
    }

    fn apply_schedule(&mut self) {
        let entries: Vec<(usize, f64, &ParsedMidi)> = self
            .project
            .tracks
            .iter()
            .enumerate()
            .flat_map(|(index, track)| track.scenes.iter().map(move |scene| (index, scene)))
            .filter_map(|(index, scene)| {
                let path = resolve(&self.project_path, &scene.file);
                self.midi.get(&path).map(|midi| (index, scene.start as f64, midi))
            })
            .collect();
        let bpm = transport_bpm(self.project.bpm);
        let seconds_per_beat = 60.0 / bpm;
        let duration = entries
            .iter()
            .map(|(_, start, midi)| start + midi.duration_beats * seconds_per_beat)
            .fold(0.0, f64::max);
        let events = build_schedule(entries, bpm);
        let tracks = self.track_states();
        self.engine.set_schedule(events, duration, tracks);
    }

    fn apply_project(&mut self) {
        self.apply_soundfont_if_changed();
        self.apply_loop();
        self.rebuild();
    }

    fn apply_soundfont_if_changed(&mut self) {
        let soundfont = resolve(&self.project_path, &self.project.soundfont);
        if soundfont != self.soundfont_path {
            match self
                .engine
                .reload_soundfont(&soundfont, &self.track_states())
            {
                Ok(()) => self.soundfont_path = soundfont,
                Err(err) => self.error = Some(err),
            }
        }
    }

    fn apply_loop(&mut self) {
        self.engine.set_loop(self.project.loop_playback);
    }

    fn rebuild(&mut self) {
        let changed_paths = self.reload_midi();
        self.apply_schedule();
        if !changed_paths.is_empty() {
            self.sync_editor_from_midi(&changed_paths);
        }
    }

    fn refresh_tracks(&mut self) {
        self.engine.apply_tracks(&self.track_states());
    }

    fn persist(&mut self) {
        project::normalize_channels(&mut self.project);
        let lock = match project::ProjectLock::acquire_timeout(
            &self.project_path,
            Duration::from_millis(500),
        ) {
            Ok(lock) => lock,
            Err(err) => {
                self.error = Some(err);
                return;
            }
        };
        let disk_fp = fingerprint(&self.project_path);
        if disk_fp != self.project_fingerprint {
            let disk = match project::load(&self.project_path) {
                Ok(disk) => disk,
                Err(err) => {
                    self.error = Some(err);
                    return;
                }
            };
            match merge_projects(&self.base_project, &self.project, &disk) {
                Ok(merged) => {
                    if let Err(err) = save(&self.project_path, &merged) {
                        self.error = Some(err);
                        return;
                    }
                    drop(lock);
                    let old = std::mem::replace(&mut self.project, merged);
                    self.after_project_written(&old);
                    self.error = None;
                }
                Err(message) => {
                    drop(lock);
                    self.error = Some(format!(
                        "工程被外部修改且冲突：{message}（已保留外部版本）"
                    ));
                    match project::load(&self.project_path) {
                        Ok(disk) => {
                            let old = std::mem::replace(&mut self.project, disk);
                            self.after_project_written(&old);
                        }
                        Err(err) => self.error = Some(err),
                    }
                }
            }
            return;
        }
        let result = save(&self.project_path, &self.project);
        drop(lock);
        match result {
            Ok(()) => {
                self.project_fingerprint = fingerprint(&self.project_path);
                self.base_project = self.project.clone();
            }
            Err(err) => self.error = Some(err),
        }
    }

    /// 工程内容被整体替换后：刷新指纹/基线，并应用声音/循环/播放队列。
    fn after_project_written(&mut self, old: &Project) {
        self.project_fingerprint = fingerprint(&self.project_path);
        self.base_project = self.project.clone();
        let midi_changed_paths = self.reload_midi();
        let midi_changed = !midi_changed_paths.is_empty();
        self.apply_soundfont_if_changed();
        self.apply_loop();
        if schedule_relevant_changed(old, &self.project) || midi_changed {
            self.apply_schedule();
        } else {
            self.refresh_tracks();
        }
        self.restore_editor_after_project_reload(midi_changed, &midi_changed_paths);
    }

    /// 重新读取发生变化的 .mid；返回是否需要重建播放队列。
    fn reload_midi(&mut self) -> Vec<PathBuf> {
        let mut changed = Vec::new();
        let mut used = HashSet::new();
        for track in &self.project.tracks {
            for scene in &track.scenes {
                if scene.file.is_empty() {
                    continue;
                }
                let path = resolve(&self.project_path, &scene.file);
                used.insert(path.clone());
                let current = fingerprint(&path);
                if self.midi_fingerprints.get(&path) == Some(&current) && self.midi.contains_key(&path)
                {
                    continue;
                }
                match midi::parse_file(&path) {
                    Ok(parsed) => {
                        self.midi.insert(path.clone(), parsed);
                        self.error = None;
                        changed.push(path.clone());
                    }
                    Err(err) => self.error = Some(err),
                }
                self.midi_fingerprints.insert(path, current);
            }
        }
        self.midi.retain(|path, _| used.contains(path));
        self.midi_fingerprints.retain(|path, _| used.contains(path));
        changed
    }

    fn watch(&mut self) {
        if self.last_watch.elapsed() < WATCH_INTERVAL {
            return;
        }
        self.last_watch = Instant::now();
        let current = fingerprint(&self.project_path);
        if current != self.project_fingerprint {
            self.project_fingerprint = current;
            let old = self.project.clone();
            match project::load(&self.project_path) {
                Ok(project) => {
                    self.project = project;
                    self.base_project = self.project.clone();
                    self.selected_track = self
                        .selected_track
                        .min(self.project.tracks.len().saturating_sub(1));
                    let schedule_changed = schedule_relevant_changed(&old, &self.project);
                    self.error = None;
                    let midi_changed_paths = self.reload_midi();
                    let midi_changed = !midi_changed_paths.is_empty();
                    self.apply_soundfont_if_changed();
                    self.apply_loop();
                    if schedule_changed || midi_changed {
                        self.apply_schedule();
                    } else {
                        self.refresh_tracks();
                    }
                    self.restore_editor_after_project_reload(
                        midi_changed,
                        &midi_changed_paths,
                    );
                    return;
                }
                Err(err) => {
                    self.error = Some(err);
                    return;
                }
            }
        }
        let changed_paths = self.reload_midi();
        if !changed_paths.is_empty() {
            self.apply_schedule();
            self.sync_editor_from_midi(&changed_paths);
        }
    }

    fn start_export(&mut self) {
        if self.export_job.is_some() {
            return;
        }
        let mut output = resolve(&self.project_path, &self.export_path);
        output.set_extension(self.export_format.extension());
        let options = ExportOptions {
            output,
            format: self.export_format,
            start: 0.0,
            end: None,
            sample_rate: render::DEFAULT_SAMPLE_RATE,
            tail_seconds: render::DEFAULT_TAIL_SECONDS,
        };
        let project_path = self.project_path.clone();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(render::export_project(&project_path, &options));
        });
        self.export_job = Some(receiver);
        self.export_status = Some("导出中…".to_owned());
        self.export_failed = false;
        self.error = None;
    }

    fn poll_export(&mut self) {
        let Some(receiver) = self.export_job.take() else {
            return;
        };
        match receiver.try_recv() {
            Ok(Ok(report)) => {
                self.export_status = Some(format!("已导出 {:.2}s", report.duration));
                self.export_failed = false;
                self.error = None;
            }
            Ok(Err(error)) => {
                self.export_status = Some("导出失败".to_owned());
                self.export_failed = true;
                self.error = Some(error);
            }
            Err(mpsc::TryRecvError::Empty) => {
                self.export_job = Some(receiver);
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                self.export_status = Some("导出失败".to_owned());
                self.export_failed = true;
                self.error = Some("导出线程意外结束".to_owned());
            }
        }
    }
}

fn transport_bpm(bpm: f64) -> f64 {
    if bpm.is_finite() && bpm > 0.0 {
        bpm
    } else {
        project::DEFAULT_BPM
    }
}

fn schedule_relevant_changed(old: &Project, new: &Project) -> bool {
    if (old.bpm - new.bpm).abs() > f64::EPSILON {
        return true;
    }
    if old.tracks.len() != new.tracks.len() {
        return true;
    }
    for (old_track, new_track) in old.tracks.iter().zip(new.tracks.iter()) {
        if old_track.scenes.len() != new_track.scenes.len() {
            return true;
        }
        for (old_scene, new_scene) in old_track.scenes.iter().zip(new_track.scenes.iter()) {
            if old_scene.file != new_scene.file {
                return true;
            }
            if (old_scene.start - new_scene.start).abs() > f32::EPSILON {
                return true;
            }
        }
    }
    false
}

/// 三方合并：`base` 是上次同步时的工程，`local` 是本进程当前内存工程，
/// `disk` 是磁盘上的外部版本。字段级策略是“谁改了用谁的”；
/// 两侧都改动同一处无法安全合并时返回错误，由调用方保留外部版本。
fn merge_projects(base: &Project, local: &Project, disk: &Project) -> Result<Project, String> {
    if local == base {
        let mut merged = disk.clone();
        project::normalize_channels(&mut merged);
        return Ok(merged);
    }
    if disk == base {
        let mut merged = local.clone();
        project::normalize_channels(&mut merged);
        return Ok(merged);
    }
    if local.tracks.len() < base.tracks.len() || disk.tracks.len() < base.tracks.len() {
        return Err("concurrent track removal".to_owned());
    }
    let mut merged = disk.clone();
    if local.soundfont != base.soundfont {
        merged.soundfont = local.soundfont.clone();
    }
    if local.loop_playback != base.loop_playback {
        merged.loop_playback = local.loop_playback;
    }
    if local.bpm != base.bpm {
        merged.bpm = local.bpm;
    }
    if local.key != base.key {
        merged.key = local.key.clone();
    }

    let max_len = base
        .tracks
        .len()
        .max(local.tracks.len())
        .max(disk.tracks.len());
    let mut tracks = Vec::with_capacity(max_len);
    for index in 0..max_len {
        let base_track = base.tracks.get(index);
        let local_track = local.tracks.get(index);
        let disk_track = disk.tracks.get(index);
        match (base_track, local_track, disk_track) {
            (Some(base_track), Some(local_track), Some(disk_track)) => {
                let mut track = disk_track.clone();
                if local_track.name != base_track.name {
                    track.name = local_track.name.clone();
                }
                if local_track.program != base_track.program {
                    track.program = local_track.program;
                }
                if local_track.volume != base_track.volume {
                    track.volume = local_track.volume;
                }
                if local_track.muted != base_track.muted {
                    track.muted = local_track.muted;
                }
                if local_track.solo != base_track.solo {
                    track.solo = local_track.solo;
                }
                if local_track.channel != base_track.channel {
                    track.channel = local_track.channel;
                }
                track.scenes = merge_scenes(
                    index,
                    &base_track.scenes,
                    &local_track.scenes,
                    &disk_track.scenes,
                )?;
                tracks.push(track);
            }
            (None, Some(local_track), None) => tracks.push(local_track.clone()),
            (None, None, Some(disk_track)) => tracks.push(disk_track.clone()),
            (None, Some(_), Some(_)) => {
                return Err(format!("track #{index} added on both sides"));
            }
            (Some(base_track), Some(local_track), None) => {
                if local_track != base_track {
                    return Err(format!(
                        "track #{index} removed externally but edited locally"
                    ));
                }
            }
            (Some(base_track), None, Some(disk_track)) => {
                if disk_track != base_track {
                    return Err(format!(
                        "track #{index} removed locally but edited externally"
                    ));
                }
            }
            (Some(_), None, None) | (None, None, None) => {}
        }
    }
    merged.tracks = tracks;
    project::normalize_channels(&mut merged);
    Ok(merged)
}

fn merge_scenes(
    track_index: usize,
    base: &[Scene],
    local: &[Scene],
    disk: &[Scene],
) -> Result<Vec<Scene>, String> {
    if local == base {
        return Ok(disk.to_vec());
    }
    if disk == base {
        return Ok(local.to_vec());
    }
    if disk.len() >= base.len() && &disk[..base.len()] == base && local.len() == base.len() {
        let mut scenes = local.to_vec();
        scenes.extend_from_slice(&disk[base.len()..]);
        return Ok(scenes);
    }
    if local.len() >= base.len() && &local[..base.len()] == base && disk.len() == base.len() {
        let mut scenes = disk.to_vec();
        scenes.extend_from_slice(&local[base.len()..]);
        return Ok(scenes);
    }
    Err(format!("track #{track_index} scenes changed on both sides"))
}

fn install_cjk_font(ctx: &egui::Context) {
    const CANDIDATES: &[&str] = &[
        "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/wenquanyi/wqy-zenhei/wqy-zenhei.ttc",
    ];
    let path = std::env::var("MIHRAY_FONT")
        .ok()
        .filter(|path| std::path::Path::new(path).is_file())
        .or_else(|| {
            CANDIDATES
                .iter()
                .find(|path| std::path::Path::new(path).is_file())
                .map(|path| (*path).to_owned())
        });
    let Some(path) = path else {
        return;
    };
    let Ok(bytes) = std::fs::read(path) else {
        return;
    };
    let mut fonts = egui::FontDefinitions::default();
    let data = std::sync::Arc::new(egui::FontData::from_owned(bytes));
    fonts.font_data.insert("cjk".to_owned(), data);
    for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        fonts
            .families
            .entry(family)
            .or_default()
            .push("cjk".to_owned());
    }
    ctx.set_fonts(fonts);
}

impl eframe::App for DawApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if !self.fonts_installed {
            self.fonts_installed = true;
            install_cjk_font(&ctx);
        }
        self.poll_export();
        self.watch();
        if self.engine.is_playing() {
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(WATCH_INTERVAL);
        }
        if !ctx.text_edit_focused()
            && ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Space))
        {
            self.engine.toggle();
        }

        let mut bpm_edit: Option<f64> = None;
        let mut bpm_commit = false;
        let mut key_edit: Option<String> = None;
        egui::Panel::top("transport").show(ui, |ui| {
            ui.horizontal(|ui| {
                let label = if self.engine.is_playing() { "Pause" } else { "Play" };
                if ui.button(label).clicked() {
                    self.engine.toggle();
                }
                if ui.button("Stop").clicked() {
                    self.engine.stop();
                }
                let duration = self.engine.duration();
                let mut position = self.engine.position() as f32;
                let slider = ui.add(
                    egui::Slider::new(&mut position, 0.0..=duration.max(0.1) as f32)
                        .show_value(false)
                        .text("position"),
                );
                if slider.changed() {
                    self.engine.seek(position as f64);
                }
                ui.label(format!(
                    "{:.2} / {:.2}s  |  {}Hz",
                    self.engine.position(),
                    duration,
                    self.engine.sample_rate()
                ));
                let mut looped = self.project.loop_playback;
                if ui.checkbox(&mut looped, "Loop").clicked() {
                    self.project.loop_playback = looped;
                    self.apply_loop();
                    self.persist();
                }
                ui.separator();
                ui.label("BPM");
                let mut bpm = transport_bpm(self.project.bpm);
                let bpm_response = ui.add(
                    egui::DragValue::new(&mut bpm)
                        .range(20.0..=400.0)
                        .speed(0.5)
                        .max_decimals(2),
                );
                if bpm_response.changed() {
                    bpm_edit = Some(bpm);
                }
                if bpm_response.drag_stopped() || bpm_response.lost_focus() {
                    bpm_commit = true;
                }
                ui.separator();
                ui.label("Key");
                let mut key = self.project.key.clone();
                egui::ComboBox::from_id_salt("project-key")
                    .selected_text(key.clone())
                    .width(64.0)
                    .show_ui(ui, |ui| {
                        for candidate in project::KEY_SIGNATURES {
                            if ui
                                .selectable_label(key == candidate, candidate)
                                .clicked()
                            {
                                key = candidate.to_owned();
                            }
                        }
                    });
                if key != self.project.key {
                    key_edit = Some(key);
                }
            });
            ui.horizontal(|ui| {
                ui.label("SoundFont:");
                let mut soundfont = self.project.soundfont.clone();
                let edited = ui
                    .add(egui::TextEdit::singleline(&mut soundfont).desired_width(300.0))
                    .changed();
                if ui.button("Apply").clicked() || (edited && ui.input(|i| i.key_pressed(egui::Key::Enter))) {
                    self.project.soundfont = soundfont;
                    self.apply_soundfont_if_changed();
                    self.persist();
                }
                ui.separator();
                ui.label("Export:");
                ui.add(egui::TextEdit::singleline(&mut self.export_path).desired_width(220.0));
                egui::ComboBox::from_id_salt("export-format")
                    .selected_text(self.export_format.label())
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut self.export_format, AudioFormat::Wav, "WAV");
                        ui.selectable_value(&mut self.export_format, AudioFormat::Mp3, "MP3");
                    });
                if ui
                    .add_enabled(self.export_job.is_none(), egui::Button::new("Export"))
                    .clicked()
                {
                    self.start_export();
                }
                if let Some(status) = &self.export_status {
                    if self.export_failed {
                        ui.colored_label(Color32::from_rgb(255, 120, 120), status);
                    } else {
                        ui.label(status);
                    }
                }
            });
            if let Some(error) = &self.error {
                ui.colored_label(Color32::from_rgb(255, 120, 120), error);
            }
        });

        if let Some(bpm) = bpm_edit {
            let bpm = transport_bpm(bpm.clamp(20.0, 400.0));
            if (self.project.bpm - bpm).abs() > f64::EPSILON {
                self.project.bpm = bpm;
                self.apply_schedule();
                if let Some(editor) = &mut self.editor {
                    editor.bpm = bpm;
                }
            }
        }
        let mut project_settings_dirty = false;
        if let Some(key) = key_edit {
            if project::is_valid_key(&key) && key != self.project.key {
                self.project.key = key;
                project_settings_dirty = true;
            }
        }
        if project_settings_dirty
            || (bpm_commit && self.project.bpm != self.base_project.bpm)
        {
            self.persist();
        }

        let mut dirty_meta = false;
        let mut dirty_mixer = false;
        let mut schedule_commit = false;
        let mut remove_scene: Option<(usize, usize)> = None;
        let mut remove_track: Option<usize> = None;
        let mut add_track = false;
        let mut create_scene_request: Option<usize> = None;
        let mut file_commit: Option<(usize, usize)> = None;
        let mut open_editor_request: Option<(usize, usize)> = None;

        egui::Panel::left("tracks")
            .default_size(300.0)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.heading("Tracks");
                    add_track = ui.button("+").clicked();
                });
                ui.separator();
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for (track_index, track) in self.project.tracks.iter_mut().enumerate() {
                        egui::Frame::group(ui.style()).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                if ui
                                    .selectable_label(self.selected_track == track_index, &track.name)
                                    .clicked()
                                {
                                    self.selected_track = track_index;
                                }
                                if ui.button("x").clicked() {
                                    remove_track = Some(track_index);
                                }
                            });
                            dirty_meta |= ui
                                .horizontal(|ui| {
                                    ui.label("Name");
                                    ui.add(egui::TextEdit::singleline(&mut track.name))
                                        .changed()
                                })
                                .inner;
                            let previous_program = track.program;
                            let channel = track.effective_channel(track_index);
                            egui::ComboBox::from_id_salt(format!("program-{track_index}"))
                                .selected_text(program_label(channel, track.program))
                                .show_ui(ui, |ui| {
                                    if channel == 9 {
                                        ui.label("GM drum kit (Ch 10)");
                                        for kit in 0..=8u8 {
                                            ui.selectable_value(
                                                &mut track.program,
                                                kit,
                                                program_label(9, kit),
                                            );
                                        }
                                    } else {
                                        for (number, name) in GM_NAMES.iter().enumerate() {
                                            ui.selectable_value(
                                                &mut track.program,
                                                number as u8,
                                                format!("{} {}", number + 1, name),
                                            );
                                        }
                                    }
                                });
                            if track.program != previous_program {
                                dirty_mixer = true;
                            }
                            dirty_mixer |= ui
                                .horizontal(|ui| {
                                    ui.label("Vol");
                                    ui.add(egui::Slider::new(&mut track.volume, 0.0..=1.0))
                                        .changed()
                                })
                                .inner;
                            dirty_mixer |= ui
                                .horizontal(|ui| {
                                    let muted = ui.checkbox(&mut track.muted, "Mute").changed();
                                    let solo = ui.checkbox(&mut track.solo, "Solo").changed();
                                    muted || solo
                                })
                                .inner;
                            ui.separator();
                            for (scene_index, scene) in track.scenes.iter_mut().enumerate() {
                                dirty_meta |= ui
                                    .horizontal(|ui| {
                                        ui.label("Scene");
                                        ui.add(
                                            egui::TextEdit::singleline(&mut scene.name)
                                                .desired_width(180.0),
                                        )
                                        .changed()
                                    })
                                    .inner;
                                ui.horizontal(|ui| {
                                    let file_response = ui.add(
                                        egui::TextEdit::singleline(&mut scene.file)
                                            .desired_width(130.0),
                                    );
                                    if file_response.lost_focus() {
                                        file_commit = Some((track_index, scene_index));
                                    }
                                    let start_response = ui.add(
                                        egui::DragValue::new(&mut scene.start)
                                            .speed(0.05)
                                            .suffix("s"),
                                    );
                                    if start_response.drag_stopped()
                                        || start_response.lost_focus()
                                    {
                                        schedule_commit = true;
                                    }
                                    if ui.small_button("Edit").clicked() {
                                        open_editor_request = Some((track_index, scene_index));
                                    }
                                    if ui.button("x").clicked() {
                                        remove_scene = Some((track_index, scene_index));
                                    }
                                });
                            }
                            if ui.button("+ Scene").clicked() {
                                create_scene_request = Some(track_index);
                            }
                        });
                    }
                });
            });

        if let Some(track_index) = create_scene_request {
            if self.create_scene(track_index).is_ok() {
                schedule_commit = true;
            }
        }
        if add_track && self.project.tracks.len() < MAX_TRACKS {
            let index = self.project.tracks.len();
            self.project.tracks.push(Track {
                name: format!("Track {}", index + 1),
                ..Track::default()
            });
            project::normalize_channels(&mut self.project);
            self.selected_track = index;
            self.refresh_tracks();
            dirty_meta = true;
        }
        if let Some((track, scene)) = remove_scene {
            self.editor = None;
            self.pending_external = false;
            self.project.tracks[track].scenes.remove(scene);
            schedule_commit = true;
        }
        if let Some(track) = remove_track {
            self.editor = None;
            self.pending_external = false;
            self.project.tracks.remove(track);
            self.selected_track = self.selected_track.min(self.project.tracks.len().saturating_sub(1));
            schedule_commit = true;
        }
        if let Some((track, scene)) = file_commit {
            if self
                .editor
                .as_ref()
                .is_some_and(|editor| editor.track == track && editor.scene == scene)
            {
                self.editor = None;
                self.pending_external = false;
            }
            schedule_commit = true;
        }
        if dirty_mixer {
            self.refresh_tracks();
        }
        if schedule_commit {
            self.rebuild();
        }
        if dirty_meta || dirty_mixer || schedule_commit {
            self.persist();
        }

        let mut editor_action = EditorAction::default();
        let position = self.engine.position();
        let editor_scene_start = self
            .editor
            .as_ref()
            .and_then(|editor| {
                self.project
                    .tracks
                    .get(editor.track)?
                    .scenes
                    .get(editor.scene)
            })
            .map(|scene| scene.start as f64)
            .unwrap_or(0.0);

        if self.pending_external
            && self
                .editor
                .as_ref()
                .is_none_or(|editor| !editor.is_dragging())
        {
            self.pending_external = false;
            if self.editor.is_some() {
                self.sync_editor_from_midi(&[]);
                editor_action.changed = false;
            }
        }

        let mut drag: Vec<(usize, usize, f32)> = Vec::new();
        let mut scene_drag_released = false;
        let mut seek: Option<f32> = None;
        let mut seek_play = false;
        let pps = self.pixels_per_second;

        egui::CentralPanel::default_margins().show(ui, |ui| {
            if self.editor.is_some() {
                let ghosts = editor_ghosts(
                    &self.project,
                    &self.project_path,
                    &self.midi,
                    self.editor.as_ref(),
                );
                if let Some(editor) = &mut self.editor {
                    editor_action =
                        editor.show_at_with_ghosts(ui, position, editor_scene_start, &ghosts);
                }
                return;
            }
            ui.horizontal(|ui| {
                ui.label("Zoom");
                ui.add(egui::Slider::new(&mut self.pixels_per_second, 10.0..=240.0).show_value(false));
                ui.label(format!("{pps:.0} px/s"));
                ui.separator();
                ui.label("双击场景打开钢琴卷帘");
            });
            let bpm = transport_bpm(self.project.bpm);
            let row_count = self.project.tracks.len();
            let timeline_height = RULER_HEIGHT + ROW_HEIGHT * row_count as f32;
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(
                    Vec2::new(GUTTER_WIDTH, ui.available_height()),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.spacing_mut().item_spacing = Vec2::ZERO;
                        let (gutter, _) = ui.allocate_exact_size(
                            Vec2::new(GUTTER_WIDTH, timeline_height),
                            Sense::hover(),
                        );
                        let origin = gutter.left_top();
                        for (index, track) in self.project.tracks.iter().enumerate() {
                            let rect = timeline::row_rect(
                                origin,
                                RULER_HEIGHT,
                                ROW_HEIGHT,
                                GUTTER_WIDTH,
                                index,
                            );
                            let response = ui.interact(
                                rect,
                                ui.id().with(("gutter-row", index)),
                                Sense::click(),
                            );
                            if response.clicked() {
                                self.selected_track = index;
                            }
                            if self.selected_track == index {
                                ui.painter().rect_filled(rect, 2.0, Color32::from_gray(55));
                            }
                            let audible = project::is_track_audible(&self.project.tracks, index);
                            let color = if track.muted {
                                Color32::from_rgb(200, 100, 100)
                            } else if !audible {
                                Color32::from_gray(110)
                            } else if track.solo {
                                Color32::from_rgb(235, 205, 95)
                            } else {
                                Color32::WHITE
                            };
                            let suffix = if track.muted {
                                " [M]"
                            } else if !audible {
                                " [--]"
                            } else if track.solo {
                                " [S]"
                            } else {
                                ""
                            };
                            ui.painter().text(
                                rect.left_top() + Vec2::new(6.0, 12.0),
                                Align2::LEFT_TOP,
                                format!("{}  {}{}", index + 1, track.name, suffix),
                                FontId::proportional(12.0),
                                color,
                            );
                        }
                    },
                );
                egui::ScrollArea::horizontal().id_salt("timeline").show(ui, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    let view_width = ((self.engine.duration() + 4.0).max(20.0) as f32) * pps;
                    let (content, _) = ui.allocate_exact_size(
                        Vec2::new(view_width, timeline_height),
                        Sense::hover(),
                    );
                    let origin = content.left_top();
                    let ruler = Rect::from_min_size(origin, Vec2::new(view_width, RULER_HEIGHT));
                    let ruler_response =
                        ui.interact(ruler, ui.id().with("timeline-ruler"), Sense::click());
                    {
                        let ruler_painter = ui.painter();
                        ruler_painter.rect_filled(ruler, 2.0, Color32::from_gray(40));
                        let step = if pps < 30.0 { 5.0 } else { 1.0 };
                        let mut second = 0.0;
                        while second * pps <= view_width {
                            let x = ruler.left() + second * pps;
                            ruler_painter.line_segment(
                                [Pos2::new(x, ruler.top()), Pos2::new(x, ruler.bottom())],
                                egui::Stroke::new(1.0, Color32::from_gray(100)),
                            );
                            ruler_painter.text(
                                Pos2::new(x + 3.0, ruler.top() + 4.0),
                                Align2::LEFT_TOP,
                                format!("{second:.0}s"),
                                FontId::proportional(11.0),
                                Color32::from_gray(200),
                            );
                            second += step;
                        }
                    }
                    if let Some(pos) = ruler_response.interact_pointer_pos() {
                        let seconds = ((pos.x - ruler.left()) / pps).max(0.0);
                        if ruler_response.double_clicked() {
                            seek = Some(seconds);
                            seek_play = true;
                        } else if ruler_response.clicked() {
                            seek = Some(seconds);
                        }
                    }

                    let visible = ui.clip_rect();
                    for (track_index, track) in self.project.tracks.iter().enumerate() {
                        let row = timeline::row_rect(
                            origin,
                            RULER_HEIGHT,
                            ROW_HEIGHT,
                            view_width,
                            track_index,
                        );
                        ui.painter().rect_filled(
                            row,
                            2.0,
                            if track_index % 2 == 0 {
                                Color32::from_gray(32)
                            } else {
                                Color32::from_gray(38)
                            },
                        );
                        ui.painter().line_segment(
                            [
                                Pos2::new(row.left(), row.bottom()),
                                Pos2::new(row.right(), row.bottom()),
                            ],
                            egui::Stroke::new(1.0, Color32::from_gray(55)),
                        );
                        for (scene_index, scene) in track.scenes.iter().enumerate() {
                            let path = resolve(&self.project_path, &scene.file);
                            let parsed = self.midi.get(&path);
                            let duration_seconds = match parsed {
                                Some(parsed) => {
                                    timeline::scene_seconds(parsed.duration_beats, bpm)
                                }
                                None => 1.0,
                            };
                            let scene_rect =
                                timeline::scene_rect(row, scene.start, duration_seconds, pps);
                            let response = ui.interact(
                                scene_rect,
                                ui.id().with(("timeline-scene", track_index, scene_index)),
                                Sense::click_and_drag(),
                            );
                            let color = TRACK_COLORS[track_index % TRACK_COLORS.len()];
                            ui.painter().rect_filled(
                                scene_rect,
                                3.0,
                                if response.dragged() {
                                    color.gamma_multiply(1.35)
                                } else {
                                    color
                                },
                            );
                            ui.painter().rect_stroke(
                                scene_rect,
                                3.0,
                                egui::Stroke::new(1.0, Color32::from_gray(220)),
                                egui::StrokeKind::Inside,
                            );
                            if let Some(parsed) = parsed {
                                let note_color = Color32::from_black_alpha(110);
                                for note_rect in timeline::thumbnail_note_rects(
                                    scene_rect,
                                    visible,
                                    &parsed.notes,
                                    parsed.duration_beats,
                                    bpm,
                                    timeline::THUMBNAIL_MAX_NOTES,
                                ) {
                                    ui.painter().rect_filled(note_rect, 0.5, note_color);
                                }
                            }
                            ui.painter().text(
                                scene_rect.left_top() + Vec2::new(5.0, 5.0),
                                Align2::LEFT_TOP,
                                &scene.name,
                                FontId::proportional(12.0),
                                Color32::WHITE,
                            );
                            if response.dragged() {
                                drag.push((
                                    track_index,
                                    scene_index,
                                    response.drag_delta().x / pps,
                                ));
                            }
                            if response.drag_stopped() {
                                scene_drag_released = true;
                            }
                            if response.clicked() {
                                self.selected_track = track_index;
                            }
                            if response.double_clicked() {
                                open_editor_request = Some((track_index, scene_index));
                            }
                        }
                    }
                    let play_x = ruler.left() + self.engine.position() as f32 * pps;
                    painter_line(
                        ui,
                        Pos2::new(play_x, ruler.top()),
                        Pos2::new(play_x, origin.y + timeline_height),
                    );
                });
            });
        });

        for &(track, scene, delta) in &drag {
            let start = &mut self.project.tracks[track].scenes[scene].start;
            *start = (*start + delta).max(0.0);
        }
        if scene_drag_released {
            self.rebuild();
            self.persist();
        }
        if let Some(position) = seek {
            self.engine.seek(position as f64);
            if seek_play {
                self.engine.play();
            }
        }
        if let Some(beat) = editor_action.seek_beats {
            let seconds = editor_scene_start + beat * 60.0 / transport_bpm(self.project.bpm);
            self.engine.seek(seconds.max(0.0));
            if editor_action.play {
                self.engine.play();
            }
        }
        if editor_action.changed {
            self.save_editor();
        }
        if editor_action.play_scene {
            if let Some(editor) = &self.editor {
                if let Some(scene) = self
                    .project
                    .tracks
                    .get(editor.track)
                    .and_then(|track| track.scenes.get(editor.scene))
                {
                    self.engine.seek(scene.start as f64);
                    self.engine.play();
                }
            }
        }
        if editor_action.close {
            self.engine.preview_cancel_all();
            self.editor = None;
            self.pending_external = false;
        }
        if !editor_action.close && !editor_action.previews.is_empty() {
            let preview_channel = self.editor.as_ref().map(|editor| {
                self.project
                    .tracks
                    .get(editor.track)
                    .map(|track| track.effective_channel(editor.track))
                    .unwrap_or((editor.track.min(15)) as u8)
            });
            if let Some(channel) = preview_channel {
                for preview in &editor_action.previews {
                    self.engine.preview_on(
                        channel,
                        preview.key,
                        preview.velocity,
                        PREVIEW_NOTE_SECONDS,
                    );
                }
            }
        }
        if let Some((track, scene)) = open_editor_request {
            self.open_editor(track, scene);
        }
        if self.pending_editor_restore.is_some()
            && self
                .editor
                .as_ref()
                .is_none_or(|editor| !editor.is_dragging())
        {
            if let Some((midi_changed, paths)) = self.pending_editor_restore.take() {
                if self.editor.is_some() {
                    self.restore_editor_after_project_reload(midi_changed, &paths);
                }
            }
        }
    }
}

/// 把其他轨道/场景的音符映射到当前钢琴窗的拍网格上，作为幽灵音符参考。
///
/// 各场景的 `start` 是时间线上的秒，而音符 start/length 是各自场景的拍；
/// 统一用工程 BPM 把场景起点的秒差换算成拍，才能与当前编辑器对齐。
fn editor_ghosts(
    project: &Project,
    project_path: &std::path::Path,
    midi: &HashMap<PathBuf, ParsedMidi>,
    editor: Option<&EditorState>,
) -> Vec<editor::GhostNote> {
    const GHOST_LIMIT: usize = 4096;
    let Some(editor) = editor else {
        return Vec::new();
    };
    let Some(open_scene) = project
        .tracks
        .get(editor.track)
        .and_then(|track| track.scenes.get(editor.scene))
    else {
        return Vec::new();
    };
    let open_start = open_scene.start as f64;
    let open_bpm = transport_bpm(project.bpm);
    let seconds_per_beat = 60.0 / open_bpm;
    let mut ghosts = Vec::new();
    'tracks: for (track_index, track) in project.tracks.iter().enumerate() {
        let color = TRACK_COLORS[track_index % TRACK_COLORS.len()].gamma_multiply(0.5);
        for (scene_index, scene) in track.scenes.iter().enumerate() {
            if track_index == editor.track && scene_index == editor.scene {
                continue;
            }
            let path = resolve(project_path, &scene.file);
            let Some(parsed) = midi.get(&path) else {
                continue;
            };
            for note in &parsed.notes {
                ghosts.push(editor::GhostNote {
                    key: note.key,
                    start: (scene.start as f64 - open_start) / seconds_per_beat + note.start,
                    length: note.length,
                    color,
                });
                if ghosts.len() >= GHOST_LIMIT {
                    break 'tracks;
                }
            }
        }
    }
    ghosts
}

fn painter_line(ui: &mut egui::Ui, from: Pos2, to: Pos2) {
    ui.painter()
        .line_segment([from, to], egui::Stroke::new(2.0, Color32::from_rgb(255, 90, 90)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drum_kit_name_clamps_to_standard() {
        assert_eq!(drum_kit_name(0), "Standard");
        assert_eq!(drum_kit_name(3), "Electronic");
        assert_eq!(drum_kit_name(20), "Standard");
    }

    #[test]
    fn program_label_uses_drum_kits_for_track_9() {
        assert_eq!(program_label(9, 0), "1 Standard");
        assert_eq!(program_label(9, 3), "4 Electronic");
        assert_eq!(program_label(9, 20), "1 Standard");
    }

    #[test]
    fn program_label_uses_gm_names_for_melodic_tracks() {
        assert_eq!(program_label(0, 0), "1 Piano");
        assert!(program_label(0, 40).starts_with("41 "));
    }

    #[test]
    fn channel_program_restricts_drum_channel_only() {
        assert_eq!(channel_program(9, 42), 8);
        assert_eq!(channel_program(9, 3), 3);
        assert_eq!(channel_program(0, 42), 42);
        assert_eq!(channel_program(15, 200), 127);
    }

    fn scene(file: &str, start: f32, name: &str) -> Scene {
        Scene {
            name: name.to_owned(),
            file: file.to_owned(),
            start,
        }
    }

    fn track(name: &str, program: u8, volume: f32, scenes: Vec<Scene>) -> Track {
        Track {
            name: name.to_owned(),
            program,
            volume,
            muted: false,
            solo: false,
            channel: None,
            scenes,
        }
    }

    fn project_with(tracks: Vec<Track>) -> Project {
        Project {
            tracks,
            ..Project::default()
        }
    }

    fn base_project() -> Project {
        project_with(vec![track(
            "Track 1",
            0,
            0.8,
            vec![scene("midi/a.mid", 0.0, "Verse")],
        )])
    }

    #[test]
    fn schedule_ignores_mixer_and_name_changes() {
        let old = base_project();
        let mut new = old.clone();
        new.tracks[0].program = 5;
        new.tracks[0].volume = 0.3;
        new.tracks[0].muted = true;
        new.tracks[0].name = "Renamed".to_owned();
        new.tracks[0].scenes[0].name = "Chorus".to_owned();
        new.soundfont = "other.sf2".to_owned();
        new.loop_playback = true;
        assert!(!schedule_relevant_changed(&old, &new));
    }

    #[test]
    fn schedule_detects_scene_start_and_file() {
        let old = base_project();
        let mut start = old.clone();
        start.tracks[0].scenes[0].start = 2.5;
        assert!(schedule_relevant_changed(&old, &start));

        let mut file = old.clone();
        file.tracks[0].scenes[0].file = "midi/b.mid".to_owned();
        assert!(schedule_relevant_changed(&old, &file));
    }

    #[test]
    fn schedule_detects_project_bpm_change() {
        let old = base_project();
        let mut new = old.clone();
        new.bpm = 90.0;
        assert!(schedule_relevant_changed(&old, &new));
    }

    #[test]
    fn schedule_detects_added_or_removed_tracks_and_scenes() {
        let old = base_project();

        let mut more_tracks = old.clone();
        more_tracks
            .tracks
            .push(track("Track 2", 0, 0.8, Vec::new()));
        assert!(schedule_relevant_changed(&old, &more_tracks));

        let mut fewer_tracks = old.clone();
        fewer_tracks.tracks.clear();
        assert!(schedule_relevant_changed(&old, &fewer_tracks));

        let mut more_scenes = old.clone();
        more_scenes.tracks[0]
            .scenes
            .push(scene("midi/b.mid", 4.0, "Chorus"));
        assert!(schedule_relevant_changed(&old, &more_scenes));

        let mut fewer_scenes = old.clone();
        fewer_scenes.tracks[0].scenes.clear();
        assert!(schedule_relevant_changed(&old, &fewer_scenes));
    }

    #[test]
    fn merge_keeps_disk_scene_and_local_volume() {
        let base = base_project();
        let mut local = base.clone();
        local.tracks[0].volume = 0.3;
        let mut disk = base.clone();
        disk.tracks[0]
            .scenes
            .push(scene("midi/b.mid", 4.0, "Chorus"));

        let merged = merge_projects(&base, &local, &disk).unwrap();

        assert_eq!(merged.tracks[0].volume, 0.3);
        assert_eq!(merged.tracks[0].scenes.len(), 2);
        assert_eq!(merged.tracks[0].scenes[1].file, "midi/b.mid");
    }

    #[test]
    fn merge_keeps_local_scene_start_and_disk_program() {
        let base = base_project();
        let mut local = base.clone();
        local.tracks[0].scenes[0].start = 2.5;
        let mut disk = base.clone();
        disk.tracks[0].program = 5;

        let merged = merge_projects(&base, &local, &disk).unwrap();

        assert_eq!(merged.tracks[0].program, 5);
        assert_eq!(merged.tracks[0].scenes[0].start, 2.5);
    }

    #[test]
    fn merge_keeps_local_new_track_and_disk_new_scene() {
        let base = base_project();
        let mut local = base.clone();
        local
            .tracks
            .push(track("Track 2", 33, 0.8, Vec::new()));
        let mut disk = base.clone();
        disk.tracks[0]
            .scenes
            .push(scene("midi/b.mid", 4.0, "Chorus"));

        let merged = merge_projects(&base, &local, &disk).unwrap();

        assert_eq!(merged.tracks.len(), 2);
        assert_eq!(merged.tracks[0].scenes.len(), 2);
        assert_eq!(merged.tracks[1].name, "Track 2");
    }

    #[test]
    fn merge_rejects_scenes_appended_on_both_sides() {
        let base = base_project();
        let mut local = base.clone();
        local.tracks[0]
            .scenes
            .push(scene("midi/l.mid", 4.0, "Local"));
        let mut disk = base.clone();
        disk.tracks[0]
            .scenes
            .push(scene("midi/d.mid", 4.0, "Disk"));

        let result = merge_projects(&base, &local, &disk);

        assert!(result.is_err());
    }

    #[test]
    fn merge_keeps_disk_soundfont_and_local_loop() {
        let base = base_project();
        let mut local = base.clone();
        local.loop_playback = true;
        let mut disk = base.clone();
        disk.soundfont = "other.sf2".to_owned();

        let merged = merge_projects(&base, &local, &disk).unwrap();

        assert_eq!(merged.soundfont, "other.sf2");
        assert!(merged.loop_playback);
    }

    #[test]
    fn merge_keeps_local_bpm_and_disk_key() {
        let base = base_project();
        let mut local = base.clone();
        local.bpm = 90.0;
        let mut disk = base.clone();
        disk.key = "Dm".to_owned();

        let merged = merge_projects(&base, &local, &disk).unwrap();

        assert_eq!(merged.bpm, 90.0);
        assert_eq!(merged.key, "Dm");
    }

    #[test]
    fn merge_keeps_local_solo_and_disk_channel() {
        let base = base_project();
        let mut local = base.clone();
        local.tracks[0].solo = true;
        let mut disk = base.clone();
        disk.tracks[0].channel = Some(3);

        let merged = merge_projects(&base, &local, &disk).unwrap();

        assert!(merged.tracks[0].solo);
        assert_eq!(merged.tracks[0].channel, Some(3));
    }

    #[test]
    fn merge_applies_disk_track_removal_when_local_untouched() {
        let mut base = base_project();
        base.tracks.push(track(
            "Track 2",
            33,
            0.8,
            vec![scene("midi/b.mid", 0.0, "Verse")],
        ));
        let local = base.clone();
        let mut disk = base.clone();
        disk.tracks.pop();

        let merged = merge_projects(&base, &local, &disk).unwrap();

        assert_eq!(merged.tracks.len(), 1);
        assert_eq!(merged.tracks[0].name, "Track 1");
    }

    #[test]
    fn merge_rejects_disk_track_removal_when_local_edited() {
        let mut base = base_project();
        base.tracks.push(track(
            "Track 2",
            33,
            0.8,
            vec![scene("midi/b.mid", 0.0, "Verse")],
        ));
        let mut local = base.clone();
        local.tracks[1].volume = 0.4;
        let mut disk = base.clone();
        disk.tracks.pop();

        let result = merge_projects(&base, &local, &disk);

        assert!(result.is_err());
    }

    #[test]
    fn merge_rejects_concurrent_track_removal() {
        let mut base = base_project();
        base.tracks.push(track(
            "Track 2",
            33,
            0.8,
            vec![scene("midi/b.mid", 0.0, "Verse")],
        ));
        let mut local = base.clone();
        local.tracks.remove(1);
        let mut disk = base.clone();
        disk.tracks[0].volume = 0.3;

        let result = merge_projects(&base, &local, &disk);

        assert!(result.is_err());
    }
}
