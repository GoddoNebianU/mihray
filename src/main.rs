mod editor;
mod engine;
mod midi;
mod project;

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Sense, Vec2};
use editor::{EditorAction, EditorState};
use engine::{build_schedule, Engine, TrackState};
use midi::ParsedMidi;
use project::{fingerprint, resolve, save, Fingerprint, Project, Scene, Track, MAX_TRACKS};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

const ROW_HEIGHT: f32 = 44.0;
const RULER_HEIGHT: f32 = 28.0;
const GUTTER_WIDTH: f32 = 150.0;
const WATCH_INTERVAL: Duration = Duration::from_millis(250);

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
            .map(|track| TrackState {
                program: track.program.min(127),
                volume: track.volume,
                muted: track.muted,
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
        self.editor = Some(EditorState::new(
            track_index,
            scene_index,
            name,
            color,
            parsed.notes,
            parsed.bpm,
            parsed.ppq,
        ));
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
        let bpm = editor.bpm;
        let ppq = editor.ppq;
        if let Err(err) = midi::write_notes(&path, &notes, bpm, ppq) {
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

    fn sync_editor_from_midi(&mut self) {
        let Some(editor) = &self.editor else {
            return;
        };
        if editor.is_dragging() {
            return;
        }
        let (track_index, scene_index) = (editor.track, editor.scene);
        let Some(path) = self.scene_path(track_index, scene_index) else {
            return;
        };
        let Some(parsed) = self.midi.get(&path).cloned() else {
            return;
        };
        if let Some(editor) = &mut self.editor {
            editor.notes = parsed.notes;
            editor.bpm = parsed.bpm;
            editor.ppq = parsed.ppq;
            editor.selected = None;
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
        let duration = entries
            .iter()
            .map(|(_, start, midi)| start + midi.duration)
            .fold(0.0, f64::max);
        let events = build_schedule(entries);
        let tracks = self.track_states();
        self.engine.set_schedule(events, duration, tracks);
    }

    fn apply_project(&mut self) {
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
        self.engine.set_loop(self.project.loop_playback);
        self.apply_schedule();
    }

    fn save_project(&mut self) {
        if let Err(err) = save(&self.project_path, &self.project) {
            self.error = Some(err);
            return;
        }
        self.project_fingerprint = fingerprint(&self.project_path);
        self.apply_project();
    }

    /// 重新读取发生变化的 .mid；返回是否需要重建播放队列。
    fn reload_midi(&mut self) -> bool {
        let mut changed = false;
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
                        changed = true;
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
            match project::load(&self.project_path) {
                Ok(project) => {
                    self.project = project;
                    self.selected_track = self.selected_track.min(self.project.tracks.len().saturating_sub(1));
                    self.editor = None;
                    self.error = None;
                    self.reload_midi();
                    self.apply_project();
                    return;
                }
                Err(err) => {
                    self.error = Some(err);
                    return;
                }
            }
        }
        if self.reload_midi() {
            self.apply_schedule();
            self.sync_editor_from_midi();
        }
    }
}

impl eframe::App for DawApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.watch();
        if self.engine.is_playing() {
            ctx.request_repaint();
        } else {
            ctx.request_repaint_after(WATCH_INTERVAL);
        }
        if ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Space)) {
            self.engine.toggle();
        }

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
                    self.engine.set_loop(looped);
                    self.save_project();
                }
            });
            ui.horizontal(|ui| {
                ui.label("SoundFont:");
                let mut soundfont = self.project.soundfont.clone();
                let edited = ui
                    .add(egui::TextEdit::singleline(&mut soundfont).desired_width(420.0))
                    .changed();
                if ui.button("Apply").clicked() || (edited && ui.input(|i| i.key_pressed(egui::Key::Enter))) {
                    self.project.soundfont = soundfont;
                    self.save_project();
                }
            });
            if let Some(error) = &self.error {
                ui.colored_label(Color32::from_rgb(255, 120, 120), error);
            }
        });

        let mut dirty = false;
        let mut remove_scene: Option<(usize, usize)> = None;
        let mut remove_track: Option<usize> = None;
        let mut add_track = false;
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
                        let frame = egui::Frame::group(ui.style()).show(ui, |ui| {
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
                            dirty |= ui
                                .horizontal(|ui| {
                                    ui.label("Name");
                                    ui.add(egui::TextEdit::singleline(&mut track.name))
                                        .changed()
                                })
                                .inner;
                            let program = track.program.min(127) as usize;
                            let response = egui::ComboBox::from_id_salt(format!("program-{track_index}"))
                                .selected_text(format!("{} {}", program + 1, GM_NAMES[program]))
                                .show_ui(ui, |ui| {
                                    for (number, name) in GM_NAMES.iter().enumerate() {
                                        if ui
                                            .selectable_value(&mut track.program, number as u8, format!("{} {}", number + 1, name))
                                            .clicked()
                                        {
                                            dirty = true;
                                        }
                                    }
                                });
                            if response.inner.is_some() {
                                dirty = true;
                            }
                            dirty |= ui
                                .horizontal(|ui| {
                                    ui.label("Vol");
                                    ui.add(egui::Slider::new(&mut track.volume, 0.0..=1.0))
                                        .changed()
                                })
                                .inner;
                            dirty |= ui.checkbox(&mut track.muted, "Mute").changed();
                            ui.separator();
                            for (scene_index, scene) in track.scenes.iter_mut().enumerate() {
                                ui.horizontal(|ui| {
                                    dirty |= ui
                                        .add(egui::TextEdit::singleline(&mut scene.file).desired_width(130.0))
                                        .changed();
                                    dirty |= ui
                                        .add(egui::DragValue::new(&mut scene.start).speed(0.05).suffix("s"))
                                        .changed();
                                    if ui.small_button("Edit").clicked() {
                                        open_editor_request = Some((track_index, scene_index));
                                    }
                                    if ui.button("x").clicked() {
                                        remove_scene = Some((track_index, scene_index));
                                    }
                                });
                            }
                            if ui.button("+ Scene").clicked() {
                                track.scenes.push(Scene {
                                    name: format!("Scene {}", track.scenes.len() + 1),
                                    file: "scene.mid".to_owned(),
                                    start: 0.0,
                                });
                                dirty = true;
                            }
                        });
                        frame.response;
                    }
                });
            });

        if add_track && self.project.tracks.len() < MAX_TRACKS {
            let index = self.project.tracks.len();
            self.project.tracks.push(Track {
                name: format!("Track {}", index + 1),
                ..Track::default()
            });
            self.selected_track = index;
            dirty = true;
        }
        if let Some((track, scene)) = remove_scene {
            self.project.tracks[track].scenes.remove(scene);
            dirty = true;
        }
        if let Some(track) = remove_track {
            self.project.tracks.remove(track);
            self.selected_track = self.selected_track.min(self.project.tracks.len().saturating_sub(1));
            dirty = true;
        }
        if dirty {
            self.save_project();
        }

        let mut editor_action = EditorAction::default();
        if let Some(editor) = &mut self.editor {
            egui::Panel::bottom("piano-roll")
                .resizable(true)
                .default_size(320.0)
                .show(ui, |ui| {
                    editor_action = editor.show(ui);
                });
        }

        let mut drag: Vec<(usize, usize, f32)> = Vec::new();
        let mut seek: Option<f32> = None;
        let pps = self.pixels_per_second;

        egui::CentralPanel::default_margins().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label("Zoom");
                ui.add(egui::Slider::new(&mut self.pixels_per_second, 10.0..=240.0).show_value(false));
                ui.label(format!("{pps:.0} px/s"));
                ui.separator();
                ui.label("双击场景打开钢琴卷帘");
            });
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(
                    Vec2::new(GUTTER_WIDTH, ui.available_height()),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.add_space(RULER_HEIGHT);
                        for (index, track) in self.project.tracks.iter().enumerate() {
                            let (rect, response) =
                                ui.allocate_exact_size(Vec2::new(GUTTER_WIDTH, ROW_HEIGHT), Sense::click());
                            if response.clicked() {
                                self.selected_track = index;
                            }
                            if self.selected_track == index {
                                ui.painter().rect_filled(rect, 2.0, Color32::from_gray(55));
                            }
                            ui.painter().text(
                                rect.left_top() + Vec2::new(6.0, 12.0),
                                Align2::LEFT_TOP,
                                format!("{}  {}", index + 1, track.name),
                                FontId::proportional(12.0),
                                if track.muted {
                                    Color32::from_rgb(200, 100, 100)
                                } else {
                                    Color32::WHITE
                                },
                            );
                        }
                    },
                );
                egui::ScrollArea::horizontal().id_salt("timeline").show(ui, |ui| {
                    ui.vertical(|ui| {
                        let view_width = ((self.engine.duration() + 4.0).max(20.0) as f32) * pps;
                        let (ruler, ruler_response) = ui.allocate_exact_size(
                            Vec2::new(view_width, RULER_HEIGHT),
                            Sense::click(),
                        );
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
                        if ruler_response.clicked() {
                            if let Some(pos) = ruler_response.interact_pointer_pos() {
                                seek = Some(((pos.x - ruler.left()) / pps).max(0.0));
                            }
                        }

                        for (track_index, track) in self.project.tracks.iter().enumerate() {
                            let (row, _) = ui.allocate_exact_size(
                                Vec2::new(view_width, ROW_HEIGHT),
                                Sense::hover(),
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
                                let length = self
                                    .midi
                                    .get(&path)
                                    .map(|midi| midi.duration as f32)
                                    .unwrap_or(1.0)
                                    .max(0.1);
                                let scene_rect = egui::Rect::from_min_size(
                                    Pos2::new(row.left() + scene.start * pps, row.top() + 5.0),
                                    Vec2::new((length * pps).max(10.0), ROW_HEIGHT - 10.0),
                                );
                                let response = ui.allocate_rect(scene_rect, Sense::click_and_drag());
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
                                ui.painter().text(
                                    scene_rect.left_top() + Vec2::new(5.0, 5.0),
                                    Align2::LEFT_TOP,
                                    &scene.name,
                                    FontId::proportional(12.0),
                                    Color32::WHITE,
                                );
                                if response.dragged() {
                                    drag.push((track_index, scene_index, response.drag_delta().x / pps));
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
                            Pos2::new(
                                play_x,
                                ruler.bottom() + self.project.tracks.len() as f32 * ROW_HEIGHT,
                            ),
                        );
                    });
                });
            });
        });

        for &(track, scene, delta) in &drag {
            let start = &mut self.project.tracks[track].scenes[scene].start;
            *start = (*start + delta).max(0.0);
        }
        if !drag.is_empty() {
            self.apply_schedule();
            self.save_project();
        }
        if let Some(position) = seek {
            self.engine.seek(position as f64);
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
            self.editor = None;
        }
        if let Some((track, scene)) = open_editor_request {
            self.open_editor(track, scene);
        }
    }
}

fn painter_line(ui: &mut egui::Ui, from: Pos2, to: Pos2) {
    ui.painter()
        .line_segment([from, to], egui::Stroke::new(2.0, Color32::from_rgb(255, 90, 90)));
}

