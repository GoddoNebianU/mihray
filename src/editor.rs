use crate::midi::MidiNote;
use eframe::egui::{
    self, Align, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Vec2,
};

const KEY_HEIGHT: f32 = 16.0;
const KEY_WIDTH: f32 = 58.0;
const DEFAULT_NOTE_LENGTH: f64 = 1.0;

#[derive(Debug, Clone, Copy, PartialEq)]
enum DragMode {
    Move,
    Resize,
}

#[derive(Debug, Clone, Copy)]
struct DragState {
    index: usize,
    mode: DragMode,
    origin_x: f32,
    start: f64,
    length: f64,
}

pub struct EditorState {
    pub track: usize,
    pub scene: usize,
    pub name: String,
    pub notes: Vec<MidiNote>,
    pub bpm: f64,
    pub ppq: u16,
    pub selected: Option<usize>,
    pub pixels_per_beat: f32,
    /// 吸附单位，单位是拍。0.25 = 十六分音符。
    pub snap: f64,
    drag: Option<DragState>,
    color: Color32,
    initial_scroll_done: bool,
}

#[derive(Debug, Default)]
pub struct EditorAction {
    pub changed: bool,
    pub close: bool,
    pub play_scene: bool,
}

impl EditorState {
    pub fn new(
        track: usize,
        scene: usize,
        name: String,
        color: Color32,
        notes: Vec<MidiNote>,
        bpm: f64,
        ppq: u16,
    ) -> Self {
        Self {
            track,
            scene,
            name,
            notes,
            bpm,
            ppq,
            selected: None,
            pixels_per_beat: 70.0,
            snap: 0.25,
            drag: None,
            color,
            initial_scroll_done: false,
        }
    }

    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    fn snap_value(&self, beats: f64) -> f64 {
        if self.snap <= 0.0 {
            beats
        } else {
            (beats / self.snap).round() * self.snap
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui) -> EditorAction {
        let mut action = EditorAction::default();
        let mut changed = false;

        ui.horizontal(|ui| {
            ui.strong(&self.name);
            if ui.button("Play scene").clicked() {
                action.play_scene = true;
            }
            if ui.button("Close").clicked() {
                action.close = true;
            }
            ui.separator();
            ui.label("Snap");
            egui::ComboBox::from_id_salt("piano-roll-snap")
                .selected_text(snap_label(self.snap))
                .show_ui(ui, |ui| {
                    for (label, value) in [
                        ("1 Bar", 4.0),
                        ("1/2", 2.0),
                        ("1/4", 1.0),
                        ("1/8", 0.5),
                        ("1/16", 0.25),
                    ] {
                        ui.selectable_value(&mut self.snap, value, label);
                    }
                });
            ui.label("Zoom");
            ui.add(
                egui::Slider::new(&mut self.pixels_per_beat, 24.0..=220.0)
                    .show_value(false),
            );
            ui.separator();
            ui.label(format!("{:.1} BPM · {} PPQ · {} notes", self.bpm, self.ppq, self.notes.len()));
        });

        ui.horizontal(|ui| {
            ui.label("Click：新建音符 · 拖动：移动 · 拖右边缘：改长度 · Delete：删除");
            if let Some(index) = self.selected {
                if let Some(note) = self.notes.get_mut(index) {
                    let mut velocity = note.velocity as i32;
                    ui.separator();
                    ui.label(format!("Key {}", note.key));
                    if ui
                        .add(egui::Slider::new(&mut velocity, 1..=127).text("Velocity"))
                        .changed()
                    {
                        note.velocity = velocity as u8;
                        changed = true;
                    }
                }
            }
        });

        if !ui.ctx().egui_wants_keyboard_input() && ui.input(|input| input.key_pressed(egui::Key::Delete)) {
            if let Some(index) = self.selected.take() {
                if index < self.notes.len() {
                    self.notes.remove(index);
                    changed = true;
                }
            }
        }

        let grid_width = (self
            .notes
            .iter()
            .map(|note| note.end())
            .fold(8.0, f64::max)
            .ceil()
            + 4.0) as f32
            * self.pixels_per_beat;

        let total_height = 128.0 * KEY_HEIGHT;
        egui::ScrollArea::both()
            .id_salt("piano-roll-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.horizontal_top(|ui| {
                    let (keys_rect, _) =
                        ui.allocate_exact_size(Vec2::new(KEY_WIDTH, total_height), Sense::hover());
                    self.draw_keys(ui, keys_rect);

                    let (grid_rect, grid_response) = ui.allocate_exact_size(
                        Vec2::new(grid_width.max(ui.available_width()), total_height),
                        Sense::click(),
                    );
                    let pointer = grid_response.interact_pointer_pos();
                    self.draw_grid(ui, grid_rect);

                    let snap = self.snap;
                    let pixels_per_beat = self.pixels_per_beat;
                    let mut drag = self.drag.take();
                    let mut selected = self.selected;
                    let mut note_hit = false;

                    for (index, note) in self.notes.iter_mut().enumerate() {
                        let note_rect = Rect::from_min_size(
                            Pos2::new(
                                grid_rect.left() + note.start as f32 * pixels_per_beat,
                                grid_rect.top()
                                    + (127.0 - note.key.min(127) as f32) * KEY_HEIGHT,
                            ),
                            Vec2::new(
                                (note.length as f32 * pixels_per_beat).max(4.0),
                                KEY_HEIGHT - 1.0,
                            ),
                        );
                        let response = ui.allocate_rect(note_rect, Sense::click_and_drag());
                        if pointer.is_some_and(|position| note_rect.contains(position)) {
                            note_hit = true;
                        }

                        let color = self
                            .color
                            .gamma_multiply(0.65 + note.velocity as f32 / 127.0 * 0.55);
                        ui.painter().rect_filled(note_rect, 2.0, color);
                        if selected == Some(index) {
                            ui.painter().rect_stroke(
                                note_rect,
                                2.0,
                                Stroke::new(1.5, Color32::WHITE),
                                egui::StrokeKind::Inside,
                            );
                        } else {
                            ui.painter().rect_stroke(
                                note_rect,
                                2.0,
                                Stroke::new(1.0, Color32::from_gray(20)),
                                egui::StrokeKind::Inside,
                            );
                        }

                        if response.clicked() {
                            selected = Some(index);
                        }
                        if response.drag_started() {
                            let position = response
                                .interact_pointer_pos()
                                .or(pointer)
                                .unwrap_or(note_rect.center());
                            let mode = if position.x >= note_rect.right() - 7.0 {
                                DragMode::Resize
                            } else {
                                DragMode::Move
                            };
                            selected = Some(index);
                            drag = Some(DragState {
                                index,
                                mode,
                                origin_x: position.x,
                                start: note.start,
                                length: note.length,
                            });
                        }
                        if response.dragged() {
                            if let Some(drag) = drag {
                                if drag.index == index {
                                    let position = response
                                        .interact_pointer_pos()
                                        .or(pointer)
                                        .unwrap_or(note_rect.center());
                                    let delta = (position.x - drag.origin_x) as f64
                                        / pixels_per_beat as f64;
                                    match drag.mode {
                                        DragMode::Move => {
                                            note.start = snap_floor(drag.start + delta, snap);
                                        }
                                        DragMode::Resize => {
                                            note.length = snap_ceil(drag.length + delta, snap);
                                        }
                                    }
                                }
                            }
                        }
                        if response.drag_stopped() {
                            if drag.is_some_and(|drag| drag.index == index) {
                                drag = None;
                                changed = true;
                            }
                        }
                    }

                    self.drag = drag;
                    self.selected = selected;

                    if grid_response.clicked() && !note_hit {
                        if let Some(position) = pointer {
                            let start = self.snap_value(
                                ((position.x - grid_rect.left()) / pixels_per_beat) as f64,
                            );
                            let key = (127.0
                                - ((position.y - grid_rect.top()) / KEY_HEIGHT).floor())
                                .clamp(0.0, 127.0) as u8;
                            self.notes.push(MidiNote {
                                key,
                                velocity: 100,
                                start: start.max(0.0),
                                length: DEFAULT_NOTE_LENGTH.min(self.snap.max(0.25)),
                            });
                            self.selected = Some(self.notes.len() - 1);
                            changed = true;
                        }
                    }

                    if !self.initial_scroll_done {
                        let focus = Rect::from_min_size(
                            Pos2::new(grid_rect.left(), grid_rect.top() + (127.0 - 60.0) * KEY_HEIGHT),
                            Vec2::new(1.0, KEY_HEIGHT),
                        );
                        ui.scroll_to_rect(focus, Some(Align::Center));
                        self.initial_scroll_done = true;
                    }
                });
            });

        action.changed = changed;
        action
    }

    fn draw_keys(&self, ui: &egui::Ui, rect: Rect) {
        let painter = ui.painter();
        for key in 0..128u8 {
            let y = rect.top() + (127.0 - key as f32) * KEY_HEIGHT;
            let row = Rect::from_min_size(
                Pos2::new(rect.left(), y),
                Vec2::new(rect.width(), KEY_HEIGHT),
            );
            let black = is_black_key(key);
            let fill = if black {
                Color32::from_gray(38)
            } else {
                Color32::from_gray(205)
            };
            painter.rect_filled(row, 0.0, fill);
            painter.line_segment(
                [row.left_top(), row.right_top()],
                Stroke::new(1.0, Color32::from_gray(120)),
            );
            if key % 12 == 0 {
                painter.text(
                    row.left_center() + Vec2::new(4.0, 0.0),
                    Align2::LEFT_CENTER,
                    format!("C{}", key as i32 / 12 - 1),
                    FontId::proportional(10.0),
                    if black { Color32::WHITE } else { Color32::BLACK },
                );
            }
        }
    }

    fn draw_grid(&self, ui: &egui::Ui, rect: Rect) {
        let painter = ui.painter();
        for key in 0..128u8 {
            let y = rect.top() + (127.0 - key as f32) * KEY_HEIGHT;
            let row = Rect::from_min_size(
                Pos2::new(rect.left(), y),
                Vec2::new(rect.width(), KEY_HEIGHT),
            );
            painter.rect_filled(
                row,
                0.0,
                if is_black_key(key) {
                    Color32::from_gray(24)
                } else {
                    Color32::from_gray(34)
                },
            );
            if key % 12 == 0 {
                painter.line_segment(
                    [row.left_top(), row.right_top()],
                    Stroke::new(1.5, Color32::from_gray(68)),
                );
            }
        }

        let beats = (rect.width() / self.pixels_per_beat).ceil() as i32;
        for beat in 0..=beats {
            let x = rect.left() + beat as f32 * self.pixels_per_beat;
            let bar = beat % 4 == 0;
            painter.line_segment(
                [Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())],
                Stroke::new(
                    if bar { 1.5 } else { 1.0 },
                    if bar {
                        Color32::from_gray(105)
                    } else {
                        Color32::from_gray(55)
                    },
                ),
            );
            if bar {
                painter.text(
                    Pos2::new(x + 3.0, rect.top() + 2.0),
                    Align2::LEFT_TOP,
                    format!("{}", beat / 4 + 1),
                    FontId::proportional(10.0),
                    Color32::from_gray(150),
                );
            }
        }
    }
}

fn is_black_key(key: u8) -> bool {
    matches!(key % 12, 1 | 3 | 6 | 8 | 10)
}

fn snap_label(snap: f64) -> &'static str {
    match snap {
        value if (value - 4.0).abs() < f64::EPSILON => "1 Bar",
        value if (value - 2.0).abs() < f64::EPSILON => "1/2",
        value if (value - 1.0).abs() < f64::EPSILON => "1/4",
        value if (value - 0.5).abs() < f64::EPSILON => "1/8",
        _ => "1/16",
    }
}

fn snap_floor(value: f64, step: f64) -> f64 {
    if step <= 0.0 {
        value.max(0.0)
    } else {
        (value / step).floor().max(0.0) * step
    }
}

fn snap_ceil(value: f64, step: f64) -> f64 {
    if step <= 0.0 {
        value.max(0.25)
    } else {
        ((value / step).ceil() * step).max(step)
    }
}
