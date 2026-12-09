mod editor;
mod engine;
mod history;
mod timeline;
mod ui;

use editor::{EditorAction, EditorState};
use eframe::egui::{self, Color32};
use engine::{ChannelState, Engine};
use mihray::midi::ParsedMidi;
use mihray::project::{self, fingerprint, resolve, Fingerprint, Project};
use mihray::render::{self, AudioFormat};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::mpsc;
use std::time::{Duration, Instant};
use ui::dialogs::Dialog;
use ui::history::ProjectHistory;
use ui::playlist::PlaylistState;
use ui::MainView;

const WATCH_INTERVAL: Duration = Duration::from_millis(100);
const PREVIEW_NOTE_SECONDS: f64 = 0.5;

pub(crate) const GM_NAMES: [&str; 128] = [
    "Piano",
    "Bright Piano",
    "Electric Grand",
    "Honky-tonk",
    "Electric Piano 1",
    "Electric Piano 2",
    "Harpsichord",
    "Clavi",
    "Celesta",
    "Glockenspiel",
    "Music Box",
    "Vibraphone",
    "Marimba",
    "Xylophone",
    "Tubular Bells",
    "Dulcimer",
    "Drawbar Organ",
    "Percussive Organ",
    "Rock Organ",
    "Church Organ",
    "Reed Organ",
    "Accordion",
    "Harmonica",
    "Tango Accordion",
    "Nylon Guitar",
    "Steel Guitar",
    "Jazz Guitar",
    "Clean Guitar",
    "Muted Guitar",
    "Overdriven Guitar",
    "Distortion Guitar",
    "Guitar Harmonics",
    "Acoustic Bass",
    "Finger Bass",
    "Pick Bass",
    "Fretless Bass",
    "Slap Bass 1",
    "Slap Bass 2",
    "Synth Bass 1",
    "Synth Bass 2",
    "Violin",
    "Viola",
    "Cello",
    "Contrabass",
    "Tremolo Strings",
    "Pizzicato Strings",
    "Harp",
    "Timpani",
    "Strings 1",
    "Strings 2",
    "Synth Strings 1",
    "Synth Strings 2",
    "Choir Aahs",
    "Voice Oohs",
    "Synth Choir",
    "Orchestra Hit",
    "Trumpet",
    "Trombone",
    "Tuba",
    "Muted Trumpet",
    "French Horn",
    "Brass Section",
    "Synth Brass 1",
    "Synth Brass 2",
    "Soprano Sax",
    "Alto Sax",
    "Tenor Sax",
    "Baritone Sax",
    "Oboe",
    "English Horn",
    "Bassoon",
    "Clarinet",
    "Piccolo",
    "Flute",
    "Recorder",
    "Pan Flute",
    "Bottle Blow",
    "Shakuhachi",
    "Whistle",
    "Ocarina",
    "Square Lead",
    "Saw Lead",
    "Calliope",
    "Chiff Lead",
    "Charang Lead",
    "Voice Lead",
    "Fifths Lead",
    "Bass + Lead",
    "New Age Pad",
    "Warm Pad",
    "Polysynth Pad",
    "Choir Pad",
    "Bowed Pad",
    "Metallic Pad",
    "Halo Pad",
    "Sweep Pad",
    "Rain FX",
    "Soundtrack FX",
    "Crystal FX",
    "Atmosphere FX",
    "Brightness FX",
    "Goblins FX",
    "Echoes FX",
    "Sci-Fi FX",
    "Sitar",
    "Banjo",
    "Shamisen",
    "Koto",
    "Kalimba",
    "Bagpipe",
    "Fiddle",
    "Shanai",
    "Tinkle Bell",
    "Agogo",
    "Steel Drums",
    "Woodblock",
    "Taiko Drum",
    "Melodic Tom",
    "Synth Drum",
    "Reverse Cymbal",
    "Guitar Fret Noise",
    "Breath Noise",
    "Seashore",
    "Bird Tweet",
    "Telephone Ring",
    "Helicopter",
    "Applause",
    "Gunshot",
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

pub(crate) const DRUM_KITS: [&str; 9] = [
    "Standard",
    "Room",
    "Power",
    "Electronic",
    "TR-808",
    "Jazz",
    "Brush",
    "Orchestra",
    "SFX",
];

fn drum_kit_name(program: u8) -> &'static str {
    DRUM_KITS
        .get(program as usize)
        .copied()
        .unwrap_or("Standard")
}

fn program_label(midi_channel: u8, program: u8) -> String {
    if midi_channel == 9 {
        let kit = if (program as usize) < DRUM_KITS.len() {
            program
        } else {
            0
        };
        format!("{} {}", kit + 1, drum_kit_name(kit))
    } else {
        let program = program.min(127);
        format!("{} {}", program + 1, GM_NAMES[program as usize])
    }
}

fn transport_bpm(bpm: f64) -> f64 {
    if bpm.is_finite() && bpm > 0.0 {
        bpm
    } else {
        project::DEFAULT_BPM
    }
}

fn channel_states(project: &Project) -> Vec<ChannelState> {
    project
        .channels
        .iter()
        .map(|channel| ChannelState {
            program: project::clamp_program_for_channel(channel.midi_channel, channel.program),
            volume: channel.volume,
            pan: channel.pan,
            muted: channel.muted,
            solo: channel.solo,
            channel: channel.midi_channel,
        })
        .collect()
}

fn main() -> eframe::Result<()> {
    let project_path = std::env::args().nth(1).map(PathBuf::from);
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
    project_path: Option<PathBuf>,
    project: Project,
    /// 最近一次成功持久化的工程快照，是撤销 diff 的权威基准。
    base_project: Project,
    history_clock: Rc<history::HistoryClock>,
    project_history: ProjectHistory,
    engine: Engine,
    patterns: HashMap<u32, ParsedMidi>,
    fingerprints: HashMap<PathBuf, Option<Fingerprint>>,
    project_fingerprint: Option<Fingerprint>,
    soundfont_path: PathBuf,
    selected_channel: Option<usize>,
    selected_pattern: Option<u32>,
    selected_track: Option<usize>,
    selected_clip: Option<(usize, usize)>,
    editor: Option<EditorState>,
    main_view: MainView,
    playlist: PlaylistState,
    dialog: Option<Dialog>,
    renaming_channel: Option<u32>,
    rename_buffer: String,
    rename_needs_focus: bool,
    error: Option<String>,
    export_path: String,
    export_format: AudioFormat,
    export_job: Option<mpsc::Receiver<Result<render::RenderReport, String>>>,
    open_picker: Option<mpsc::Receiver<Option<PathBuf>>>,
    export_status: Option<String>,
    export_failed: bool,
    last_watch: Instant,
    fonts_installed: bool,
}

impl DawApp {
    fn new(project_path: Option<PathBuf>) -> Result<Self, String> {
        let project_path = ui::lifecycle::normalize_project_path(
            project_path.unwrap_or_else(|| PathBuf::from("project.json")),
        );
        project::ensure_parent_dir(&project_path)?;
        let project = if project_path.exists() {
            project::load(&project_path)?
        } else {
            let project = Project::default();
            project::save(&project_path, &project)?;
            project
        };
        let soundfont_path = resolve(&project_path, &project.soundfont);
        let engine = Engine::new(&soundfont_path, None)?;
        let selected_channel = (!project.channels.is_empty()).then_some(0);
        let selected_pattern = project.patterns.first().map(|pattern| pattern.id);
        let selected_track = (!project.tracks.is_empty()).then_some(0);
        let mut app = Self {
            project_path: Some(project_path),
            base_project: project.clone(),
            history_clock: Rc::new(history::HistoryClock::new()),
            project_history: ProjectHistory::default(),
            project,
            engine,
            patterns: HashMap::new(),
            fingerprints: HashMap::new(),
            project_fingerprint: None,
            soundfont_path,
            selected_channel,
            selected_pattern,
            selected_track,
            selected_clip: None,
            editor: None,
            main_view: MainView::Playlist,
            playlist: PlaylistState::new(),
            dialog: None,
            renaming_channel: None,
            rename_buffer: String::new(),
            rename_needs_focus: false,
            error: None,
            export_path: "export.wav".to_owned(),
            export_format: AudioFormat::Wav,
            export_job: None,
            open_picker: None,
            export_status: None,
            export_failed: false,
            last_watch: Instant::now(),
            fonts_installed: false,
        };
        app.project_fingerprint = fingerprint(&app.project_file());
        app.load_patterns();
        app.apply_schedule();
        Ok(app)
    }

    pub(crate) fn project_file(&self) -> PathBuf {
        self.project_path
            .clone()
            .unwrap_or_else(|| PathBuf::from("project.json"))
    }

    pub(crate) fn channel_states(&self) -> Vec<ChannelState> {
        channel_states(&self.project)
    }
}

fn install_cjk_font(ctx: &egui::Context) {
    const CANDIDATES: &[&str] = &[
        "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/wenquanyi/wqy-zenhei/wqy-zenhei.ttc",
    ];
    let path = std::env::var("MIHRAY_FONT")
        .ok()
        .filter(|path| Path::new(path).is_file())
        .or_else(|| {
            CANDIDATES
                .iter()
                .find(|path| Path::new(path).is_file())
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

fn square_corners(ctx: &egui::Context) {
    ctx.all_styles_mut(|style| {
        let visuals = &mut style.visuals;
        visuals.window_corner_radius = egui::CornerRadius::ZERO;
        visuals.menu_corner_radius = egui::CornerRadius::ZERO;
        for widget in [
            &mut visuals.widgets.noninteractive,
            &mut visuals.widgets.inactive,
            &mut visuals.widgets.hovered,
            &mut visuals.widgets.active,
            &mut visuals.widgets.open,
        ] {
            widget.corner_radius = egui::CornerRadius::ZERO;
        }
    });
}

impl eframe::App for DawApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if !self.fonts_installed {
            self.fonts_installed = true;
            install_cjk_font(&ctx);
            square_corners(&ctx);
        }
        self.poll_export();
        self.poll_open_picker(&ctx);
        self.watch();
        // 编辑器刚记录了新的音符步骤：项目重做栈失效，保持撤销/重做线性。
        if self.history_clock.take_editor_write() {
            self.project_history.clear_redo();
        }
        if self.engine.is_playing() {
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(WATCH_INTERVAL);
        }
        if self.project_path.is_some()
            && !ctx.text_edit_focused()
            && ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Space))
        {
            self.engine.toggle();
        }
        if self.project_path.is_some() && !ctx.text_edit_focused() && !self.undo_blocked() {
            let redo = ctx.input_mut(|input| {
                input.consume_key(egui::Modifiers::CTRL | egui::Modifiers::SHIFT, egui::Key::Z)
            }) || ctx.input_mut(|input| input.consume_key(egui::Modifiers::CTRL, egui::Key::Y));
            if redo {
                self.redo();
            } else if ctx.input_mut(|input| input.consume_key(egui::Modifiers::CTRL, egui::Key::Z)) {
                self.undo();
            }
        }

        egui::Panel::top("menubar").show(ui, |ui| {
            ui::menubar::show(self, ui);
        });
        egui::Panel::top("transport").show(ui, |ui| {
            self.transport(ui);
        });
        egui::Panel::top("tabs").show(ui, |ui| {
            self.tabs(ui);
        });
        egui::Panel::bottom("status").show(ui, |ui| {
            ui::status_bar(self, ui);
        });
        if self.project_path.is_some() {
            egui::Panel::left("browser")
                .default_size(340.0)
                .show(ui, |ui| {
                    ui::browser::show(self, ui);
                });
        }

        let position = self.engine.position();
        let scene_start_seconds = self
            .editor
            .as_ref()
            .and_then(|editor| self.editor_clip_start_beats(editor.pattern_id))
            .map(|beats| beats * 60.0 / transport_bpm(self.project.bpm))
            .unwrap_or(0.0);
        let mut editor_taken = self.editor.take();
        let undo_available = editor_taken
            .as_ref()
            .and_then(|editor| editor.top_undo_seq())
            .is_some()
            || self.project_history.top_undo_seq().is_some();
        let redo_available = editor_taken
            .as_ref()
            .and_then(|editor| editor.top_redo_seq())
            .is_some()
            || self.project_history.top_redo_seq().is_some();
        if let Some(editor) = editor_taken.as_mut() {
            editor.set_undo_availability(undo_available, redo_available);
        }
        let mut editor_action = EditorAction::default();
        egui::CentralPanel::default_margins().show(ui, |ui| {
            if let Some(editor) = editor_taken.as_mut() {
                editor_action = editor.show_at_with_ghosts(ui, position, scene_start_seconds, &[]);
            } else if self.project_path.is_none() {
                self.welcome(ui);
            } else if self.main_view == MainView::Mixer {
                ui::mixer::show(self, ui);
            } else {
                ui::playlist::show(self, ui);
            }
        });
        if let Some(editor) = editor_taken.as_ref() {
            if let Some(index) = self
                .project
                .channels
                .iter()
                .position(|channel| channel.midi_channel == editor.selected_channel)
            {
                self.selected_channel = Some(index);
            }
        }
        if self.editor.is_none() {
            self.editor = editor_taken;
        }
        self.handle_editor_action(editor_action);
        ui::dialogs::show(self, &ctx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mihray::project::Channel;

    #[test]
    fn drum_kit_name_clamps_to_standard() {
        assert_eq!(drum_kit_name(0), "Standard");
        assert_eq!(drum_kit_name(3), "Electronic");
        assert_eq!(drum_kit_name(20), "Standard");
    }

    #[test]
    fn program_label_uses_drum_kits_for_channel_9() {
        assert_eq!(program_label(9, 0), "1 Standard");
        assert_eq!(program_label(9, 3), "4 Electronic");
        assert_eq!(program_label(9, 20), "1 Standard");
    }

    #[test]
    fn program_label_uses_gm_names_for_melodic_channels() {
        assert_eq!(program_label(0, 0), "1 Piano");
        assert!(program_label(0, 40).starts_with("41 "));
    }

    #[test]
    fn channel_states_map_each_channel_and_clamp_drum_program() {
        let project = Project {
            channels: vec![
                Channel {
                    id: 0,
                    midi_channel: 0,
                    program: 40,
                    volume: 0.5,
                    pan: -1.0,
                    ..Channel::default()
                },
                Channel {
                    id: 1,
                    midi_channel: 9,
                    program: 42,
                    ..Channel::default()
                },
            ],
            ..Project::default()
        };
        let states = channel_states(&project);
        assert_eq!(states.len(), 2);
        assert_eq!(states[0].channel, 0);
        assert_eq!(states[0].program, 40);
        assert_eq!(states[0].volume, 0.5);
        assert_eq!(states[0].pan, -1.0);
        assert_eq!(states[1].channel, 9);
        assert_eq!(states[1].program, 8);
    }

    #[test]
    fn transport_bpm_falls_back_to_default() {
        assert_eq!(transport_bpm(90.0), 90.0);
        assert_eq!(transport_bpm(0.0), project::DEFAULT_BPM);
        assert_eq!(transport_bpm(f64::NAN), project::DEFAULT_BPM);
    }
}
