use mihray::midi::MidiNote;
use eframe::egui::{
    self, Align, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Vec2,
};
use std::path::PathBuf;

const KEY_HEIGHT: f32 = 16.0;
const KEY_WIDTH: f32 = 58.0;
const DEFAULT_NOTE_LENGTH: f64 = 1.0;
const HISTORY_LIMIT: usize = 100;
const PLAYHEAD_COLOR: Color32 = Color32::from_rgb(255, 90, 90);

/// 一次撤销/重做快照：整份音符列表以及速度/PPQ。
///
/// 保存 bpm/ppq 是必须的——外部（CLI）可能只改速度而不改音符，
/// 撤销时必须把三者一起恢复，否则 `save_editor` 会写回错误的速度。
#[derive(Debug, Clone, PartialEq)]
struct Snapshot {
    notes: Vec<MidiNote>,
    bpm: f64,
    ppq: u16,
}

/// 音符列表的撤销/重做快照。只保存整份快照，避免记录增量。
#[derive(Debug, Default)]
struct History {
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
}

impl History {
    fn new() -> Self {
        Self::default()
    }

    /// 在修改音符之前调用：压入旧快照，丢弃最旧的一项，并清空重做栈。
    fn record(&mut self, snapshot: Snapshot) {
        self.undo.push(snapshot);
        if self.undo.len() > HISTORY_LIMIT {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    /// 撤销：返回上一个快照，并把当前状态放入重做栈。
    fn undo(&mut self, current: Snapshot) -> Option<Snapshot> {
        let snapshot = self.undo.pop()?;
        self.redo.push(current);
        if self.redo.len() > HISTORY_LIMIT {
            self.redo.remove(0);
        }
        Some(snapshot)
    }

    /// 重做：返回下一个快照，并把当前状态放回撤销栈（不清空重做栈）。
    fn redo(&mut self, current: Snapshot) -> Option<Snapshot> {
        let snapshot = self.redo.pop()?;
        self.undo.push(current);
        if self.undo.len() > HISTORY_LIMIT {
            self.undo.remove(0);
        }
        Some(snapshot)
    }

}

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
    origin_y: f32,
    key: u8,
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
    pub     snap: f64,
    drag: Option<DragState>,
    drag_snapshot: Option<Snapshot>,
    velocity_dragging: bool,
    history: History,
    color: Color32,
    initial_scroll_done: bool,
    source: Option<PathBuf>,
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
            drag_snapshot: None,
            velocity_dragging: false,
            history: History::new(),
            color,
            initial_scroll_done: false,
            source: None,
        }
    }

    pub fn set_source(&mut self, path: PathBuf) {
        self.source = Some(path);
    }

    pub fn source(&self) -> Option<&std::path::Path> {
        self.source.as_deref()
    }

    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            notes: self.notes.clone(),
            bpm: self.bpm,
            ppq: self.ppq,
        }
    }

    fn restore_snapshot(&mut self, snapshot: Snapshot) {
        self.notes = snapshot.notes;
        self.bpm = snapshot.bpm;
        self.ppq = snapshot.ppq;
        self.selected = None;
    }

    /// 外部（代理/CLI）重写音符后同步到编辑器。
    ///
    /// 内容完全一致时不做任何修改，返回 false（避免每 100ms 轮询都写一次撤销栈）。
    /// 否则把当前音符/速度/PPQ 作为一次撤销快照压入历史，再替换为外部内容。
    pub fn apply_external_notes(&mut self, notes: Vec<MidiNote>, bpm: f64, ppq: u16) -> bool {
        if self.notes == notes && self.bpm == bpm && self.ppq == ppq {
            return false;
        }
        self.drag = None;
        self.drag_snapshot = None;
        self.history.record(self.snapshot());
        self.notes = notes;
        self.bpm = bpm;
        self.ppq = ppq;
        self.selected = None;
        true
    }

    /// 工程重载后更新轨道/场景标识，保留撤销历史与当前音符。
    pub fn retarget(&mut self, track: usize, scene: usize, name: String, color: Color32) {
        self.track = track;
        self.scene = scene;
        self.name = name;
        self.color = color;
        self.selected = None;
    }

    fn snap_value(&self, beats: f64) -> f64 {
        if self.snap <= 0.0 {
            beats
        } else {
            (beats / self.snap).round() * self.snap
        }
    }

    pub fn show_at(
        &mut self,
        ui: &mut egui::Ui,
        position_seconds: f64,
        scene_start_seconds: f64,
    ) -> EditorAction {
        let mut action = EditorAction::default();
        let mut changed = false;

        let beats = (position_seconds - scene_start_seconds) * self.bpm / 60.0;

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

        let mut velocity_edit: Option<(usize, u8)> = None;
        let mut velocity_snapshot = false;
        let mut velocity_started = false;
        let mut velocity_stopped = false;
        let velocity_dragging = self.velocity_dragging;
        ui.horizontal(|ui| {
            ui.label("Click：新建音符 · 拖动：移动 · 拖右边缘：改长度 · Delete：删除");
            if let Some(index) = self.selected {
                if let Some(note) = self.notes.get(index) {
                    let mut velocity = note.velocity as i32;
                    ui.separator();
                    ui.label(format!("Key {}", note.key));
                    let response =
                        ui.add(egui::Slider::new(&mut velocity, 1..=127).text("Velocity"));
                    if response.changed() {
                        velocity_edit = Some((index, velocity as u8));
                    }
                    if response.drag_started() {
                        velocity_started = true;
                    }
                    if response.drag_stopped() {
                        velocity_stopped = true;
                    }
                    if response.changed()
                        && !response.dragged()
                        && !velocity_dragging
                        && !velocity_started
                    {
                        velocity_snapshot = true;
                    }
                }
            }
        });
        if velocity_started && !velocity_dragging {
            velocity_snapshot = true;
        }
        if velocity_started {
            self.velocity_dragging = true;
        }
        if velocity_stopped {
            self.velocity_dragging = false;
        }
        if velocity_snapshot {
            self.history.record(self.snapshot());
        }
        if let Some((index, velocity)) = velocity_edit {
            if let Some(note) = self.notes.get_mut(index) {
                note.velocity = velocity;
            }
            changed = true;
        }

        if !ui.ctx().text_edit_focused() {
            let redo = ui.input_mut(|input| {
                input.consume_key(
                    egui::Modifiers::CTRL | egui::Modifiers::SHIFT,
                    egui::Key::Z,
                )
            }) || ui.input_mut(|input| {
                input.consume_key(egui::Modifiers::CTRL, egui::Key::Y)
            });
            if redo {
                let current = self.snapshot();
                if let Some(snapshot) = self.history.redo(current) {
                    self.restore_snapshot(snapshot);
                    changed = true;
                }
            } else if ui.input_mut(|input| {
                input.consume_key(egui::Modifiers::CTRL, egui::Key::Z)
            }) {
                let current = self.snapshot();
                if let Some(snapshot) = self.history.undo(current) {
                    self.restore_snapshot(snapshot);
                    changed = true;
                }
            }
        }

        if !ui.ctx().text_edit_focused() && ui.input(|input| input.key_pressed(egui::Key::Delete)) {
            if let Some(index) = self.selected.take() {
                if index < self.notes.len() {
                    self.history.record(self.snapshot());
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
                    if drag.is_some_and(|current_drag| current_drag.index >= self.notes.len()) {
                        drag = None;
                        self.drag_snapshot = None;
                    }
                    let mut selected = self.selected;
                    let mut note_hit = false;
                    let mut delete_request: Option<usize> = None;

                    let note_count = self.notes.len();
                    for index in 0..note_count {
                        let (note_start, note_key, note_length, note_velocity) = {
                            let note = &self.notes[index];
                            (note.start, note.key, note.length, note.velocity)
                        };
                        let note_rect = Rect::from_min_size(
                            Pos2::new(
                                grid_rect.left() + note_start as f32 * pixels_per_beat,
                                grid_rect.top()
                                    + (127.0 - note_key.min(127) as f32) * KEY_HEIGHT,
                            ),
                            Vec2::new(
                                (note_length as f32 * pixels_per_beat).max(4.0),
                                KEY_HEIGHT - 1.0,
                            ),
                        );
                        let response = ui.allocate_rect(note_rect, Sense::click_and_drag());
                        if pointer.is_some_and(|position| note_rect.contains(position)) {
                            note_hit = true;
                        }

                        let color = self
                            .color
                            .gamma_multiply(0.65 + note_velocity as f32 / 127.0 * 0.55);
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
                        if response.secondary_clicked() {
                            delete_request = Some(index);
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
                                origin_y: position.y,
                                key: note_key,
                                start: note_start,
                                length: note_length,
                            });
                            self.drag_snapshot = Some(self.snapshot());
                        }
                        if response.dragged() {
                            if let Some(current_drag) = drag {
                                if current_drag.index == index {
                                    let position = response
                                        .interact_pointer_pos()
                                        .or(pointer)
                                        .unwrap_or(note_rect.center());
                                    let delta = (position.x - current_drag.origin_x) as f64
                                        / pixels_per_beat as f64;
                                    let note = &mut self.notes[index];
                                    match current_drag.mode {
                                        DragMode::Move => {
                                            note.start = snap_floor(current_drag.start + delta, snap);
                                            note.key = key_from_vertical_drag(
                                                current_drag.key,
                                                position.y - current_drag.origin_y,
                                            );
                                        }
                                        DragMode::Resize => {
                                            note.length =
                                                snap_ceil(current_drag.length + delta, snap);
                                        }
                                    }
                                }
                            }
                        }
                        if response.drag_stopped()
                            && drag.is_some_and(|current_drag| current_drag.index == index)
                        {
                            drag = None;
                            if let Some(snapshot) = self.drag_snapshot.take() {
                                self.history.record(snapshot);
                            }
                            changed = true;
                        }
                    }

                    self.drag = drag;
                    self.selected = selected;

                    if let Some(index) = delete_request {
                        if index < self.notes.len() {
                            self.history.record(self.snapshot());
                            self.notes.remove(index);
                            self.selected = None;
                            changed = true;
                        }
                    }

                    if grid_response.clicked() && !note_hit {
                        if let Some(position) = pointer {
                            let start = self.snap_value(
                                ((position.x - grid_rect.left()) / pixels_per_beat) as f64,
                            );
                            let key = (127.0
                                - ((position.y - grid_rect.top()) / KEY_HEIGHT).floor())
                                .clamp(0.0, 127.0) as u8;
                            self.history.record(self.snapshot());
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

                    if beats.is_finite()
                        && beats >= 0.0
                        && beats <= (grid_rect.width() / pixels_per_beat) as f64
                    {
                        let x = grid_rect.left() + beats as f32 * pixels_per_beat;
                        ui.painter().with_clip_rect(grid_rect).line_segment(
                            [
                                Pos2::new(x, grid_rect.top()),
                                Pos2::new(x, grid_rect.bottom()),
                            ],
                            Stroke::new(2.0, PLAYHEAD_COLOR),
                        );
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

fn key_from_vertical_drag(origin_key: u8, delta_y: f32) -> u8 {
    let semitones = (delta_y / KEY_HEIGHT).round() as i16;
    (origin_key as i16 - semitones).clamp(0, 127) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(key: u8, start: f64) -> MidiNote {
        MidiNote {
            key,
            velocity: 100,
            start,
            length: 1.0,
        }
    }

    fn snap(notes: Vec<MidiNote>) -> Snapshot {
        Snapshot {
            notes,
            bpm: 120.0,
            ppq: 480,
        }
    }

    #[test]
    fn history_undo_redo_roundtrip() {
        let mut history = History::new();
        let a = snap(vec![note(60, 0.0)]);
        let b = snap(vec![note(60, 0.0), note(64, 1.0)]);

        history.record(a.clone());
        assert_eq!(history.undo(b.clone()), Some(a.clone()));
        assert_eq!(history.undo(a.clone()), None);
        assert_eq!(history.redo(a.clone()), Some(b.clone()));
        assert_eq!(history.redo(b.clone()), None);
    }

    #[test]
    fn history_caps_at_100() {
        let mut history = History::new();
        for i in 0..101 {
            history.record(snap(vec![note(60, i as f64)]));
        }
        assert_eq!(history.undo.len(), HISTORY_LIMIT);
        assert_eq!(history.undo.first(), Some(&snap(vec![note(60, 1.0)])));
        assert_eq!(history.undo.last(), Some(&snap(vec![note(60, 100.0)])));
    }

    #[test]
    fn history_redo_cleared_on_record() {
        let mut history = History::new();
        history.record(snap(vec![note(60, 0.0)]));
        assert_eq!(
            history.undo(snap(vec![note(61, 0.0)])),
            Some(snap(vec![note(60, 0.0)]))
        );
        assert_eq!(history.redo.len(), 1);

        history.record(snap(vec![note(62, 0.0)]));
        assert!(history.redo.is_empty());
    }

    fn editor_with(notes: Vec<MidiNote>) -> EditorState {
        EditorState::new(
            0,
            0,
            "Track / Scene".to_owned(),
            Color32::RED,
            notes,
            120.0,
            480,
        )
    }

    #[test]
    fn external_notes_record_one_undo_step() {
        let old = vec![note(60, 0.0)];
        let new = vec![note(62, 1.0)];
        let mut editor = editor_with(old.clone());

        assert!(editor.apply_external_notes(new.clone(), 120.0, 480));
        assert_eq!(editor.notes, new);
        assert_eq!(editor.history.undo.len(), 1);

        let current = editor.snapshot();
        let restored = editor.history.undo(current).unwrap();
        editor.restore_snapshot(restored);
        assert_eq!(editor.notes, old);

        let current = editor.snapshot();
        let redone = editor.history.redo(current).unwrap();
        editor.restore_snapshot(redone);
        assert_eq!(editor.notes, new);
    }

    #[test]
    fn external_notes_identical_is_noop() {
        let notes = vec![note(60, 0.0)];
        let mut editor = editor_with(notes.clone());

        assert!(!editor.apply_external_notes(notes.clone(), 120.0, 480));
        assert!(editor.history.undo.is_empty());
        assert_eq!(editor.notes, notes);
    }

    #[test]
    fn two_external_steps_two_undos() {
        let a = vec![note(60, 0.0)];
        let b = vec![note(62, 1.0)];
        let c = vec![note(64, 2.0)];
        let mut editor = editor_with(a.clone());

        assert!(editor.apply_external_notes(b.clone(), 120.0, 480));
        assert!(editor.apply_external_notes(c.clone(), 120.0, 480));
        assert_eq!(editor.history.undo.len(), 2);

        let current = editor.snapshot();
        let restored = editor.history.undo(current).unwrap();
        editor.restore_snapshot(restored);
        assert_eq!(editor.notes, b);

        let current = editor.snapshot();
        let restored = editor.history.undo(current).unwrap();
        editor.restore_snapshot(restored);
        assert_eq!(editor.notes, a);
    }

    #[test]
    fn retarget_keeps_history() {
        let a = vec![note(60, 0.0)];
        let b = vec![note(62, 1.0)];
        let mut editor = editor_with(a.clone());
        assert!(editor.apply_external_notes(b.clone(), 120.0, 480));

        editor.retarget(2, 3, "Other / Scene".to_owned(), Color32::BLUE);
        assert_eq!(editor.track, 2);
        assert_eq!(editor.scene, 3);
        assert_eq!(editor.name, "Other / Scene");
        assert_eq!(editor.color, Color32::BLUE);
        assert!(editor.selected.is_none());
        assert_eq!(editor.history.undo.len(), 1);

        let current = editor.snapshot();
        let restored = editor.history.undo(current).unwrap();
        editor.restore_snapshot(restored);
        assert_eq!(editor.notes, a);
    }

    #[test]
    fn undo_restores_bpm_and_ppq() {
        // Given: 编辑器在 120/480 下有一份快照被记录。
        let mut editor = editor_with(vec![note(60, 0.0)]);
        editor.history.record(editor.snapshot());

        // When: 速度/PPQ 被修改（模拟本地操作），随后撤销。
        editor.notes = vec![note(64, 2.0)];
        editor.bpm = 90.0;
        editor.ppq = 960;
        let current = editor.snapshot();
        let restored = editor.history.undo(current).unwrap();
        editor.restore_snapshot(restored);

        // Then: 音符、速度、PPQ 全部回到快照状态。
        assert_eq!(editor.notes, vec![note(60, 0.0)]);
        assert_eq!(editor.bpm, 120.0);
        assert_eq!(editor.ppq, 480);
    }

    #[test]
    fn external_bpm_change_is_undoable() {
        // Given: 只有 BPM 发生外部变化，音符相同。
        let notes = vec![note(60, 0.0)];
        let mut editor = editor_with(notes.clone());

        // When: 应用只改 BPM/PPQ 的外部变化。
        assert!(editor.apply_external_notes(notes.clone(), 90.0, 960));
        assert_eq!(editor.bpm, 90.0);
        assert_eq!(editor.ppq, 960);
        assert_eq!(editor.history.undo.len(), 1);

        let current = editor.snapshot();
        let restored = editor.history.undo(current).unwrap();
        editor.restore_snapshot(restored);

        // Then: 撤销同时恢复 BPM 与 PPQ。
        assert_eq!(editor.bpm, 120.0);
        assert_eq!(editor.ppq, 480);
        assert_eq!(editor.notes, notes);
    }

    #[test]
    fn vertical_drag_maps_to_pitch() {
        // 向上拖动（delta_y 为负）升高音高。
        assert_eq!(key_from_vertical_drag(60, -KEY_HEIGHT * 2.0), 62);
        // 向下拖动降低音高。
        assert_eq!(key_from_vertical_drag(60, KEY_HEIGHT * 3.0), 57);
        // 半音按四舍五入。
        assert_eq!(key_from_vertical_drag(60, KEY_HEIGHT * 0.4), 60);
        assert_eq!(key_from_vertical_drag(60, KEY_HEIGHT * 0.6), 59);
        // 限制在 0..=127。
        assert_eq!(key_from_vertical_drag(1, KEY_HEIGHT * 5.0), 0);
        assert_eq!(key_from_vertical_drag(126, -KEY_HEIGHT * 10.0), 127);
    }
}
