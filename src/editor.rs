//! FL Studio 风格钢琴卷帘。
//!
//! 结构：顶部工具栏 + 时间标尺 + 左侧钢琴键盘 + 音符网格 + 可调整高度的力度事件窗。
//! 交互全部在同一个 `Ui` 内手工布局与命中测试，不使用 `ScrollArea` 或逐音符控件。
//!
//! 撤销不变量：任何会修改音符列表/速度/PPQ 的操作，都必须先记录一份 `Snapshot`；
//! 拖动类操作在手势开始时保存快照，松开指针时若确实产生过修改才压入历史（一次手势 = 一步撤销）。

mod commands;
mod input;
mod notes;
mod paint;
mod properties;
#[cfg(test)]
mod tests;

use notes::*;
use crate::history::HistoryClock;
use eframe::egui::{
    self, Align, Align2, Color32, CursorIcon, FontId, Key, Modifiers, PointerButton, Pos2, Rect,
    Sense, Stroke, StrokeKind, Vec2,
};
use crate::ui::theme::{self, color, note, piano};
use crate::ui::widgets::{controls, panel};
use mihray::midi::MidiNote;
use mihray::project::Articulation;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;

// ---- 常量与配色 ------------------------------------------------------------

const HISTORY_LIMIT: usize = 100;

/// 默认行高；测试里的纵向拖拽换算也使用它。
const KEY_HEIGHT: f32 = 14.0;
const MIN_KEY_HEIGHT: f32 = 5.0;
const MAX_KEY_HEIGHT: f32 = 30.0;

const MIN_PPB: f32 = 8.0;
const MAX_PPB: f32 = 400.0;
const DEFAULT_PPB: f32 = 70.0;

const RULER_H: f32 = 22.0;
const KEYS_W: f32 = 64.0;
const SPLIT_H: f32 = 6.0;

const MIN_VELOCITY_H: f32 = 60.0;
const MAX_VELOCITY_FRACTION: f32 = 0.45;
const DEFAULT_VELOCITY_H: f32 = 84.0;

/// 底部水平滚动条高度。力度窗可见时它从力度窗里让出；隐藏时才会缩小网格。
const SCROLLBAR_H: f32 = 14.0;
/// 滚动条滑块最小宽度，保证超长场景下仍可抓取。
const SCROLLBAR_MIN_THUMB: f32 = 24.0;

/// 同一音高的试听节流窗口（秒）。避免每个拖动帧都触发音频事件。
const PREVIEW_REPEAT_SECONDS: f64 = 0.05;

/// 音符右边缘用于拉伸的命中宽度（像素）。
const NOTE_EDGE_SLOP: f32 = 7.0;
/// 音符最小长度（拍），1/32。
const MIN_LENGTH: f64 = 1.0 / 32.0;
const DEFAULT_NOTE_LENGTH: f64 = 1.0;


/// 非活动通道的音符淡出系数，让当前编辑通道保持醒目。
const INACTIVE_CHANNEL_DIM: f32 = 0.32;

const SNAP_OPTIONS: [(&str, f64); 7] = [
    ("无", 0.0),
    ("1/32", 0.125),
    ("1/16", 0.25),
    ("1/8", 0.5),
    ("1/4", 1.0),
    ("1/2", 2.0),
    ("1 小节", 4.0),
];

// ---- 撤销快照 --------------------------------------------------------------

/// 一次撤销/重做快照：整份音符列表以及 PPQ。
///
/// BPM 属于工程级传输权威（project.bpm），撤销只恢复音符与 PPQ，
/// 绝不回退工程速度。
#[derive(Debug, Clone, PartialEq)]
struct Snapshot {
    notes: Vec<MidiNote>,
    ppq: u16,
}

/// 音符列表的撤销/重做快照。只保存整份快照，避免记录增量。
/// 每项携带共享单调时钟分配的序号，供应用级撤销栈统一排序。
#[derive(Debug)]
struct History {
    clock: Rc<HistoryClock>,
    undo: Vec<(u64, Snapshot)>,
    redo: Vec<(u64, Snapshot)>,
}

impl Default for History {
    fn default() -> Self {
        Self::new()
    }
}

impl History {
    fn new() -> Self {
        Self {
            clock: Rc::new(HistoryClock::new()),
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }

    /// 在修改音符之前调用：压入旧快照，丢弃最旧的一项，并清空重做栈。
    fn record(&mut self, snapshot: Snapshot) {
        let seq = self.clock.next();
        self.clock.mark_editor_write();
        self.undo.push((seq, snapshot));
        if self.undo.len() > HISTORY_LIMIT {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    /// 撤销：返回上一个快照，并把当前状态放入重做栈。
    fn undo(&mut self, current: Snapshot) -> Option<Snapshot> {
        let (seq, snapshot) = self.undo.pop()?;
        self.redo.push((seq, current));
        if self.redo.len() > HISTORY_LIMIT {
            self.redo.remove(0);
        }
        Some(snapshot)
    }

    /// 重做：返回下一个快照，并把当前状态放回撤销栈（不清空重做栈）。
    fn redo(&mut self, current: Snapshot) -> Option<Snapshot> {
        let (seq, snapshot) = self.redo.pop()?;
        self.undo.push((seq, current));
        if self.undo.len() > HISTORY_LIMIT {
            self.undo.remove(0);
        }
        Some(snapshot)
    }

    /// 撤销栈顶序号；为空时返回 `None`。
    fn top_undo_seq(&self) -> Option<u64> {
        self.undo.last().map(|(seq, _)| *seq)
    }

    /// 重做栈顶序号；为空时返回 `None`。
    fn top_redo_seq(&self) -> Option<u64> {
        self.redo.last().map(|(seq, _)| *seq)
    }

    fn clear_redo(&mut self) {
        self.redo.clear();
    }

    fn clear_history(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }
}

// ---- 公共类型 --------------------------------------------------------------

/// 其他场景投影到当前卷帘的“幽灵音符”。
///
/// `start`/`length` 已经换算到本场景的拍时间轴，仅用于显示，不参与编辑。
#[derive(Debug, Clone, Copy)]
pub struct GhostNote {
    pub key: u8,
    pub start: f64,
    pub length: f64,
    pub color: Color32,
}

/// 需要主程序试听的单个音符（音高/力度）。主程序按轨道实际通道转发。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PreviewNote {
    pub key: u8,
    pub velocity: u8,
    /// 持续试听（按住琴键）为 true；绘制/拖拽等一次性试听为 false。
    pub sustained: bool,
}

#[derive(Debug, Default)]
pub struct EditorAction {
    pub changed: bool,
    pub close: bool,
    pub play_scene: bool,
    /// 标尺点击请求定位到的拍位置；由主程序按工程 BPM 换算为秒。
    pub seek_beats: Option<f64>,
    /// 标尺双击时为 true，表示定位后立即播放。
    pub play: bool,
    /// 本帧累积的试听事件，由主程序转发给音频回调。
    pub previews: Vec<PreviewNote>,
    /// 本帧需要停止的持续试听音高（先于 `previews` 处理）。
    pub preview_offs: Vec<u8>,
    /// 用户在卷帘内修改了活动通道的发音法；主程序负责持久化。
    pub articulation: Option<(u8, Articulation)>,
    /// 请求应用级撤销；由主程序统一分发，避免与全局快捷键重复触发。
    pub undo: bool,
    /// 请求应用级重做；由主程序统一分发，避免与全局快捷键重复触发。
    pub redo: bool,
}

/// 卷帘工具栏可切换的 MIDI 通道描述。由主程序注入。
#[derive(Debug, Clone)]
pub struct EditorChannel {
    pub midi_channel: u8,
    pub name: String,
    pub articulation: Articulation,
}

// ---- 工具与手势 ------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tool {
    Draw,
    Paint,
    Select,
    Delete,
    Slice,
}

const ALL_TOOLS: [Tool; 5] = [
    Tool::Draw,
    Tool::Paint,
    Tool::Select,
    Tool::Delete,
    Tool::Slice,
];

impl Tool {
    fn label(self) -> &'static str {
        match self {
            Tool::Draw => "绘制",
            Tool::Paint => "画笔",
            Tool::Select => "选择",
            Tool::Delete => "删除",
            Tool::Slice => "切开",
        }
    }

    fn hint(self) -> &'static str {
        match self {
            Tool::Draw => "绘制 (P)：左键新建/按住拖长度，Ctrl+点击多选，Ctrl+B 复制",
            Tool::Paint => "画笔 (B)：拖动连续画音符",
            Tool::Select => "选择 (E)：Ctrl 多选，空白处框选",
            Tool::Delete => "删除 (D)：点击/拖动删除",
            Tool::Slice => "切开 (C)：竖向拖动切开音符",
        }
    }

    fn shortcut(self) -> Key {
        match self {
            Tool::Draw => Key::P,
            Tool::Paint => Key::B,
            Tool::Select => Key::E,
            Tool::Delete => Key::D,
            Tool::Slice => Key::C,
        }
    }
}

/// 当前指针手势。手势期间 `is_dragging()` 为 true，主程序据此推迟外部热重载。
#[derive(Debug, Clone)]
enum Gesture {
    Pan {
        last_pos: Pos2,
    },
    Create {
        index: usize,
        start: f64,
        initial_length: f64,
    },
    Move {
        press_x: f32,
        press_y: f32,
        /// (音符索引, 起始拍, 音高)
        originals: Vec<(usize, f64, u8)>,
    },
    Resize {
        press_x: f32,
        /// (音符索引, 起始拍, 原长度)
        originals: Vec<(usize, f64, f64)>,
    },
    Marquee {
        origin: Pos2,
        base: Vec<usize>,
    },
    Paint {
        last_key: i32,
        last_cell: i64,
    },
    Delete,
    Erase,
    Slice {
        beat: f64,
    },
    Velocity {
        targets: Vec<usize>,
        sweep: bool,
    },
    Scrollbar {
        start_left: f64,
        press_x: f32,
    },
}

/// 双击音符打开的属性窗口状态。
#[derive(Debug, Clone)]
struct NoteProps {
    index: usize,
    /// 窗口打开时的快照；第一次真正修改时才压入历史。
    snapshot: Snapshot,
    recorded: bool,
    anchor: Pos2,
}

// ---- 视图与布局 ------------------------------------------------------------

/// 手工视图变换。所有几何计算都从这一份不可变数据出发，便于测试与绘制。
#[derive(Debug, Clone, Copy)]
struct View {
    grid: Rect,
    left_beat: f64,
    ppb: f32,
    key_height: f32,
    scroll_y: f32,
}

impl View {
    fn x_of(&self, beat: f64) -> f32 {
        self.grid.left() + (beat - self.left_beat) as f32 * self.ppb
    }

    fn beat_at(&self, x: f32) -> f64 {
        self.left_beat + ((x - self.grid.left()) / self.ppb) as f64
    }

    fn row_top(&self, key: i32) -> f32 {
        self.grid.top() + (127.0 - key as f32) * self.key_height - self.scroll_y
    }

    fn key_at(&self, y: f32) -> i32 {
        let kh = self.key_height.max(1.0);
        (127.0 - ((y - self.grid.top() + self.scroll_y) / kh).floor()) as i32
    }

    fn note_rect(&self, note: &MidiNote) -> Rect {
        let width = (note.length as f32 * self.ppb).max(4.0);
        Rect::from_min_size(
            Pos2::new(self.x_of(note.start), self.row_top(note.key as i32)),
            Vec2::new(width, (self.key_height - 1.0).max(2.0)),
        )
    }
}

#[derive(Debug, Clone, Copy)]
struct Zones {
    area: Rect,
    grid: Rect,
    keys: Rect,
    ruler: Rect,
    velocity: Rect,
    velocity_label: Rect,
    splitter: Rect,
    hscroll: Rect,
}

#[derive(Debug, Clone, Copy)]
struct PointerFrame {
    primary_pressed: bool,
    primary_released: bool,
    primary_down: bool,
    secondary_pressed: bool,
    secondary_down: bool,
    secondary_released: bool,
    middle_pressed: bool,
    middle_released: bool,
    middle_down: bool,
    press_pos: Option<Pos2>,
    hover_pos: Option<Pos2>,
    interact_pos: Option<Pos2>,
    modifiers: Modifiers,
    time: f64,
}

// ---- 编辑器状态 ------------------------------------------------------------

pub struct EditorState {
    pub pattern_id: u32,
    pub name: String,
    pub notes: Vec<MidiNote>,
    pub bpm: f64,
    pub ppq: u16,
    /// 新建音符落到的 MIDI 通道 0..=15。
    pub selected_channel: u8,
    /// 主程序注入的通道列表；为空时工具栏不显示通道选择器。
    pub channels: Vec<EditorChannel>,
    /// 当前/最后选中的音符，镜像 `selection` 的最后一个元素。
    pub selected: Option<usize>,
    pub pixels_per_beat: f32,
    /// 吸附单位，单位是拍。0.25 = 十六分音符。
    pub snap: f64,

    // ---- 视图状态 ----
    left_beat: f64,
    key_height: f32,
    scroll_y: f32,
    velocity_height: f32,
    show_velocity: bool,
    show_ghosts: bool,
    initial_view_done: bool,

    // ---- 交互状态 ----
    tool: Tool,
    selection: Vec<usize>,
    gesture: Option<Gesture>,
    gesture_snapshot: Option<Snapshot>,
    gesture_dirty: bool,
    /// 最近一次触碰/创建的音符长度，绘制新音符时沿用。
    last_length: f64,
    last_key: u8,
    key_flash: Option<(u8, f64)>,
    props: Option<NoteProps>,
    /// 待主程序取走的试听事件（每帧结束时排空）。
    preview_queue: Vec<PreviewNote>,
    /// 待主程序取走的持续试听停止事件（每帧结束时排空）。
    preview_off_queue: Vec<u8>,
    /// 当前按住的琴键音高；松开或失焦时发出对应 note-off。
    held_key: Option<u8>,
    /// 上一次试听的音高与时间，用于节流。
    last_preview: Option<(u8, f64)>,

    history: History,
    /// 应用级撤销/重做是否可用；每帧由主程序注入，涵盖工程快照历史。
    undo_available: bool,
    redo_available: bool,
    color: Color32,
    source: Option<PathBuf>,
}

fn held_key_should_release(held: bool, primary_down: bool, focused: bool) -> bool {
    held && (!primary_down || !focused)
}

impl EditorState {
    pub fn new(
        pattern_id: u32,
        name: String,
        color: Color32,
        notes: Vec<MidiNote>,
        bpm: f64,
        ppq: u16,
    ) -> Self {
        Self {
            pattern_id,
            name,
            notes,
            bpm,
            ppq,
            selected_channel: 0,
            channels: Vec::new(),
            selected: None,
            pixels_per_beat: DEFAULT_PPB,
            snap: 0.25,
            left_beat: 0.0,
            key_height: KEY_HEIGHT,
            scroll_y: 0.0,
            velocity_height: DEFAULT_VELOCITY_H,
            show_velocity: true,
            show_ghosts: true,
            initial_view_done: false,
            tool: Tool::Draw,
            selection: Vec::new(),
            gesture: None,
            gesture_snapshot: None,
            gesture_dirty: false,
            last_length: 0.0,
            last_key: 60,
            key_flash: None,
            props: None,
            preview_queue: Vec::new(),
            preview_off_queue: Vec::new(),
            held_key: None,
            last_preview: None,
            history: History::new(),
            undo_available: false,
            redo_available: false,
            color,
            source: None,
        }
    }

    pub fn set_source(&mut self, path: PathBuf) {
        self.source = Some(path);
    }

    pub fn source(&self) -> Option<&std::path::Path> {
        self.source.as_deref()
    }

    #[allow(dead_code)]
    pub fn set_channels(&mut self, channels: Vec<EditorChannel>) {
        self.channels = channels;
    }

    fn active_channel(&self) -> Option<&EditorChannel> {
        self.channels
            .iter()
            .find(|channel| channel.midi_channel == self.selected_channel)
    }

    /// 更新活动通道的发音法；值确实变化时返回 (midi_channel, 新值)。
    fn apply_articulation_change(
        &mut self,
        articulation: Articulation,
    ) -> Option<(u8, Articulation)> {
        let index = self
            .channels
            .iter()
            .position(|channel| channel.midi_channel == self.selected_channel)?;
        if self.channels[index].articulation == articulation {
            return None;
        }
        self.channels[index].articulation = articulation;
        Some((self.selected_channel, articulation))
    }

    pub fn is_dragging(&self) -> bool {
        self.gesture.is_some()
    }

    // ---- Edit 菜单公开入口（供主程序转发，不改变原有行为） ----------------

    /// Edit → Undo；返回音符/PPQ 是否变化。
    pub fn menu_undo(&mut self) -> bool {
        self.undo()
    }

    /// Edit → Redo；返回音符/PPQ 是否变化。
    pub fn menu_redo(&mut self) -> bool {
        self.redo()
    }

    /// Edit → Select All；只改变选择，不改变音符内容。
    pub fn menu_select_all(&mut self) -> bool {
        self.select_all();
        false
    }

    /// Edit → Delete；返回是否真的删除了音符。
    pub fn menu_delete(&mut self) -> bool {
        self.delete_selection()
    }

    /// 注入应用级共享时钟，使音符历史与工程快照历史共享单调序号。
    pub fn set_clock(&mut self, clock: Rc<HistoryClock>) {
        self.history.clock = clock;
    }

    /// 注入应用级撤销/重做可用状态（包含工程快照历史）。
    pub fn set_undo_availability(&mut self, can_undo: bool, can_redo: bool) {
        self.undo_available = can_undo;
        self.redo_available = can_redo;
    }

    /// 撤销栈顶序号；供应用级撤销栈比较排序。
    pub fn top_undo_seq(&self) -> Option<u64> {
        self.history.top_undo_seq()
    }

    /// 重做栈顶序号；供应用级撤销栈比较排序。
    pub fn top_redo_seq(&self) -> Option<u64> {
        self.history.top_redo_seq()
    }

    /// 清空重做栈；应用级重做被外部步骤覆盖时调用。
    pub fn clear_redo(&mut self) {
        self.history.clear_redo();
    }

    /// 清空全部音符历史；切换文件或关闭工程时调用。
    pub fn clear_history(&mut self) {
        self.history.clear_history();
    }

    /// 手势或音符属性窗口占用输入时，应用级快捷键应让路。
    pub fn blocks_shortcuts(&self) -> bool {
        self.gesture.is_some() || self.props.is_some()
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            notes: self.notes.clone(),
            ppq: self.ppq,
        }
    }

    fn restore_snapshot(&mut self, snapshot: Snapshot) {
        self.cancel_gesture();
        self.notes = snapshot.notes;
        self.ppq = snapshot.ppq;
        self.clear_selection();
    }

    /// 外部（代理/CLI）重写音符后同步到编辑器。
    ///
    /// 内容完全一致时不做任何修改，返回 false（避免每 100ms 轮询都写一次撤销栈）。
    /// 否则取消当前手势，把当前音符/PPQ 作为一次撤销快照压入历史，再替换为外部内容。
    /// 传入的文件 BPM 仅作兼容保留，绝不覆盖工程级 BPM。
    pub fn apply_external_notes(&mut self, notes: Vec<MidiNote>, _file_bpm: f64, ppq: u16) -> bool {
        if self.notes == notes && self.ppq == ppq {
            return false;
        }
        self.cancel_gesture();
        self.history.record(self.snapshot());
        self.notes = notes;
        self.ppq = ppq;
        self.clear_selection();
        true
    }

    /// 工程重载后更新 pattern 标识，保留撤销历史与当前音符。
    pub fn retarget(&mut self, pattern_id: u32, name: String, color: Color32) {
        self.cancel_gesture();
        self.pattern_id = pattern_id;
        self.name = name;
        self.color = color;
        self.clear_selection();
    }

    #[allow(dead_code)]
    pub fn show_at(
        &mut self,
        ui: &mut egui::Ui,
        position_seconds: f64,
        scene_start_seconds: f64,
    ) -> EditorAction {
        self.show_at_with_ghosts(ui, position_seconds, scene_start_seconds, &[])
    }

    pub fn show_at_with_ghosts(
        &mut self,
        ui: &mut egui::Ui,
        position_seconds: f64,
        scene_start_seconds: f64,
        ghosts: &[GhostNote],
    ) -> EditorAction {
        let mut action = EditorAction::default();
        let mut changed = false;

        ui.spacing_mut().item_spacing = Vec2::new(6.0, 3.0);
        ui.spacing_mut().button_padding = Vec2::new(6.0, 2.0);
        let full_area = ui.available_rect_before_wrap();
        ui.painter().rect_filled(full_area, 0.0, color::BG);

        // ---- 工具栏第一行 ----
        ui.horizontal(|ui| {
            ui.label(
                egui::RichText::new(&self.name)
                    .size(theme::FONT_TITLE)
                    .strong()
                    .color(color::TEXT),
            );
            panel::badge(ui, "钢琴卷帘");
            ui.add_space(theme::SPACE_XS);
            if ui
                .add(egui::Button::new("▶ 播放场景").min_size(egui::vec2(0.0, theme::CONTROL_COMPACT)))
                .clicked()
            {
                action.play_scene = true;
            }
            if ui
                .add(egui::Button::new("关闭").min_size(egui::vec2(0.0, theme::CONTROL_COMPACT)))
                .clicked()
            {
                action.close = true;
            }
            ui.separator();
            let can_undo = self.undo_available;
            if ui
                .add_enabled(
                    can_undo,
                    egui::Button::new("撤销").min_size(egui::vec2(0.0, theme::CONTROL_COMPACT)),
                )
                .clicked()
            {
                action.undo = true;
            }
            let can_redo = self.redo_available;
            if ui
                .add_enabled(
                    can_redo,
                    egui::Button::new("重做").min_size(egui::vec2(0.0, theme::CONTROL_COMPACT)),
                )
                .clicked()
            {
                action.redo = true;
            }
            ui.separator();
            if ui
                .add(egui::Button::new("全选").min_size(egui::vec2(0.0, theme::CONTROL_COMPACT)))
                .clicked()
            {
                self.select_all();
            }
            if ui
                .add(egui::Button::new("取消").min_size(egui::vec2(0.0, theme::CONTROL_COMPACT)))
                .clicked()
            {
                self.clear_selection();
            }
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                panel::numeric(
                    ui,
                    format!(
                        "{:.1} BPM · {} PPQ · {} 音符",
                        self.bpm,
                        self.ppq,
                        self.notes.len()
                    ),
                );
            });
        });
        panel::hairline(ui);

        // ---- 工具栏第二行（工具条） ----
        let mut fit_requested = false;
        ui.horizontal_wrapped(|ui| {
            for tool in ALL_TOOLS {
                let response = controls::chip_tab(ui, self.tool == tool, tool.label());
                if response.clicked() {
                    self.tool = tool;
                }
                response.on_hover_text(tool.hint());
            }
            if !self.channels.is_empty() {
                ui.separator();
                ui.label(egui::RichText::new("通道").size(theme::FONT_SMALL).color(color::TEXT_MUTED));
                let mut selected = self.selected_channel;
                let active_name = self
                    .active_channel()
                    .map(|channel| channel.name.clone())
                    .unwrap_or_else(|| format!("Ch {}", self.selected_channel + 1));
                egui::ComboBox::from_id_salt("piano-roll-channel")
                    .width(132.0)
                    .selected_text(format!("{active_name} · Ch {}", selected + 1))
                    .show_ui(ui, |ui| {
                        for channel in &self.channels {
                            ui.selectable_value(
                                &mut selected,
                                channel.midi_channel,
                                format!("{} · Ch {}", channel.name, channel.midi_channel + 1),
                            );
                        }
                    });
                if selected != self.selected_channel {
                    self.selected_channel = selected;
                    self.clear_selection();
                }
                let current_articulation = self
                    .channels
                    .iter()
                    .find(|channel| channel.midi_channel == self.selected_channel)
                    .map(|channel| channel.articulation);
                if let Some(current_articulation) = current_articulation {
                    let mut articulation = current_articulation;
                    egui::ComboBox::from_id_salt("piano-roll-articulation")
                        .width(96.0)
                        .selected_text(articulation.label())
                        .show_ui(ui, |ui| {
                            for candidate in Articulation::ALL {
                                ui.selectable_value(&mut articulation, candidate, candidate.label());
                            }
                        });
                    if articulation != current_articulation {
                        action.articulation = self.apply_articulation_change(articulation);
                    }
                }
            }
            ui.separator();
            ui.label(egui::RichText::new("吸附").size(theme::FONT_SMALL).color(color::TEXT_MUTED));
            egui::ComboBox::from_id_salt("piano-roll-snap")
                .width(64.0)
                .selected_text(snap_label(self.snap))
                .show_ui(ui, |ui| {
                    for (label, value) in SNAP_OPTIONS {
                        ui.selectable_value(&mut self.snap, value, label);
                    }
                });
            ui.separator();
            ui.label(egui::RichText::new("水平").size(theme::FONT_SMALL).color(color::TEXT_MUTED));
            if controls::icon_button(ui, "-", "水平缩小").clicked() {
                self.pixels_per_beat = (self.pixels_per_beat / 1.25).clamp(MIN_PPB, MAX_PPB);
            }
            if controls::icon_button(ui, "+", "水平放大").clicked() {
                self.pixels_per_beat = (self.pixels_per_beat * 1.25).clamp(MIN_PPB, MAX_PPB);
            }
            if ui
                .add(egui::Button::new("适配").min_size(egui::vec2(0.0, theme::CONTROL_COMPACT)))
                .clicked()
            {
                fit_requested = true;
            }
            ui.separator();
            ui.label(egui::RichText::new("垂直").size(theme::FONT_SMALL).color(color::TEXT_MUTED));
            if controls::icon_button(ui, "-", "垂直缩小").clicked() {
                self.key_height = (self.key_height / 1.2).clamp(MIN_KEY_HEIGHT, MAX_KEY_HEIGHT);
            }
            if controls::icon_button(ui, "+", "垂直放大").clicked() {
                self.key_height = (self.key_height * 1.2).clamp(MIN_KEY_HEIGHT, MAX_KEY_HEIGHT);
            }
            ui.separator();
            ui.toggle_value(&mut self.show_velocity, "力度窗")
                .on_hover_text("显示底部力度事件窗");
            ui.toggle_value(&mut self.show_ghosts, "幽灵")
                .on_hover_text("显示其他轨道/场景的音符作为参考");
        });
        panel::hairline(ui);

        // ---- 画布布局 ----
        let area = ui.available_rect_before_wrap();
        ui.allocate_rect(area, Sense::hover());
        if area.width() < 240.0 || area.height() < 180.0 {
            ui.painter().text(
                area.center(),
                Align2::CENTER_CENTER,
                "窗口太小，无法显示钢琴卷帘",
                FontId::proportional(13.0),
                color::TEXT_MUTED,
            );
            action.preview_offs = std::mem::take(&mut self.preview_off_queue);
            action.previews = std::mem::take(&mut self.preview_queue);
            action.changed = changed;
            return action;
        }

        let max_velocity_h = (area.height() * MAX_VELOCITY_FRACTION).max(MIN_VELOCITY_H);
        let velocity_h = if self.show_velocity {
            self.velocity_height.clamp(MIN_VELOCITY_H, max_velocity_h)
        } else {
            0.0
        };
        if self.show_velocity {
            self.velocity_height = velocity_h.max(MIN_VELOCITY_H);
        }

        let grid_left = area.left() + KEYS_W;
        let grid_top = area.top() + RULER_H;
        let scrollbar_top = area.bottom() - SCROLLBAR_H;
        let grid_bottom = if self.show_velocity {
            area.bottom() - velocity_h - SPLIT_H
        } else {
            scrollbar_top - SPLIT_H
        };
        let grid = Rect::from_min_max(
            Pos2::new(grid_left, grid_top),
            Pos2::new(area.right(), grid_bottom),
        );
        let zones = Zones {
            area,
            grid,
            keys: Rect::from_min_max(
                Pos2::new(area.left(), grid_top),
                Pos2::new(grid_left, grid_bottom),
            ),
            ruler: Rect::from_min_max(
                Pos2::new(grid_left, area.top()),
                Pos2::new(area.right(), grid_top),
            ),
            velocity: Rect::from_min_max(
                Pos2::new(grid_left, grid_bottom + SPLIT_H),
                Pos2::new(area.right(), scrollbar_top),
            ),
            velocity_label: Rect::from_min_max(
                Pos2::new(area.left(), grid_bottom + SPLIT_H),
                Pos2::new(grid_left, scrollbar_top),
            ),
            splitter: Rect::from_min_max(
                Pos2::new(grid_left, grid_bottom),
                Pos2::new(area.right(), grid_bottom + SPLIT_H),
            ),
            hscroll: Rect::from_min_max(
                Pos2::new(area.left(), scrollbar_top),
                Pos2::new(area.right(), area.bottom()),
            ),
        };

        if fit_requested {
            self.left_beat = 0.0;
            let beats = self.total_beats().max(1.0);
            let usable = (zones.grid.width() - 12.0).max(32.0);
            self.pixels_per_beat = (usable / beats as f32).clamp(MIN_PPB, MAX_PPB);
        }

        // 初始视图：把 C4（key 60）放在网格垂直中央。
        if !self.initial_view_done {
            self.scroll_y = (127.0 - 60.0) * self.key_height + self.key_height * 0.5
                - zones.grid.height() * 0.5;
            self.initial_view_done = true;
        }
        self.clamp_view(zones.grid);

        // ---- 交互区域 ----
        let grid_response = ui.interact(
            zones.grid,
            ui.id().with("piano-roll-grid"),
            Sense::click_and_drag(),
        );
        let keys_response = ui.interact(
            zones.keys,
            ui.id().with("piano-roll-keys"),
            Sense::click_and_drag(),
        );
        let velocity_response = if self.show_velocity {
            ui.interact(
                zones.velocity,
                ui.id().with("piano-roll-velocity"),
                Sense::click_and_drag(),
            )
        } else {
            ui.interact(
                Rect::NOTHING,
                ui.id().with("piano-roll-velocity-hidden"),
                Sense::hover(),
            )
        };
        let splitter_response = ui.interact(
            zones.splitter,
            ui.id().with("piano-roll-splitter"),
            Sense::drag(),
        );
        let ruler_response = ui.interact(
            zones.ruler,
            ui.id().with("piano-roll-ruler"),
            Sense::click(),
        );

        // ---- 快捷键 ----
        changed |= self.handle_shortcuts(ui);

        // ---- 滚轮/缩放 ----
        self.handle_wheel(ui, &zones, &keys_response, &velocity_response);
        self.clamp_view(zones.grid);

        // ---- 指针手势 ----
        changed |= self.handle_pointer(
            ui,
            zones,
            View {
                grid: zones.grid,
                left_beat: self.left_beat,
                ppb: self.pixels_per_beat,
                key_height: self.key_height,
                scroll_y: self.scroll_y,
            },
            &grid_response,
            &splitter_response,
        );

        // 手势可能改变音符总长度，重新夹紧视图并构造最终变换。
        self.clamp_view(zones.grid);
        let view = View {
            grid: zones.grid,
            left_beat: self.left_beat,
            ppb: self.pixels_per_beat,
            key_height: self.key_height,
            scroll_y: self.scroll_y,
        };

        if let Some(pos) = ruler_response.interact_pointer_pos() {
            if ruler_response.double_clicked() {
                action.seek_beats = Some(ruler_seek_beat(view, pos.x));
                action.play = true;
            } else if ruler_response.clicked() {
                action.seek_beats = Some(ruler_seek_beat(view, pos.x));
                action.play = false;
            }
        }

        let now = ui.input(|i| i.time);
        if self.key_flash.is_some_and(|(_, until)| now >= until) {
            self.key_flash = None;
        }

        // ---- 光标与悬停信息 ----
        let hover_pos = ui.input(|i| i.pointer.hover_pos());
        let over_grid = ui.rect_contains_pointer(zones.grid);
        let over_keys = ui.rect_contains_pointer(zones.keys);
        let over_velocity = self.show_velocity && ui.rect_contains_pointer(zones.velocity);
        let over_splitter = self.show_velocity && ui.rect_contains_pointer(zones.splitter);
        let over_hscroll = ui.rect_contains_pointer(zones.hscroll);

        let hovered_note = if over_grid {
            hover_pos.and_then(|pos| hit_test_note(&self.notes, view, pos, self.selected_channel))
        } else {
            None
        };
        let hover_key = if over_grid {
            hover_pos.map(|pos| view.key_at(pos.y).clamp(0, 127))
        } else {
            None
        };
        let velocity_bars =
            velocity_bar_rects(&self.notes, view, zones.velocity, self.selected_channel);
        let hovered_velocity = if over_velocity {
            hover_pos.and_then(|pos| velocity_hit(&velocity_bars, pos))
        } else {
            None
        };

        let mut cursor = CursorIcon::Default;
        if matches!(self.gesture, Some(Gesture::Pan { .. })) {
            cursor = CursorIcon::Grabbing;
        } else if over_splitter || splitter_response.dragged_by(PointerButton::Primary) {
            cursor = CursorIcon::ResizeVertical;
        } else if over_grid {
            if let Some(pos) = hover_pos {
                if note_edge_at(&self.notes, view, pos, self.selected_channel).is_some() {
                    cursor = CursorIcon::ResizeHorizontal;
                } else if hovered_note.is_some() {
                    cursor = CursorIcon::PointingHand;
                } else {
                    cursor = CursorIcon::Crosshair;
                }
            }
        } else if over_keys || over_velocity || over_hscroll {
            cursor = CursorIcon::PointingHand;
        } else if ui.rect_contains_pointer(zones.ruler)
            || (self.show_velocity && ui.rect_contains_pointer(zones.velocity_label))
        {
            cursor = CursorIcon::Grab;
        }
        ui.ctx().set_cursor_icon(cursor);

        // ---- 绘制 ----
        let playhead_beats = (position_seconds - scene_start_seconds) * self.bpm / 60.0;
        self.paint_canvas(
            ui,
            &zones,
            view,
            ghosts,
            playhead_beats,
            hover_pos,
            hovered_note,
            hover_key,
            hovered_velocity,
            &velocity_bars,
            now,
        );

        // ---- 音符属性窗口 ----
        let ctx = ui.ctx().clone();
        if self.show_props_window(&ctx) {
            changed = true;
        }

        if self.key_flash.is_some() || self.held_key.is_some() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(50));
        }

        action.preview_offs = std::mem::take(&mut self.preview_off_queue);
        action.previews = std::mem::take(&mut self.preview_queue);
        action.changed = changed;
        action
    }

    // ---- 视图辅助 ---------------------------------------------------------

    fn total_beats(&self) -> f64 {
        let end = self
            .notes
            .iter()
            .map(|note| {
                let end = note.end();
                if end.is_finite() {
                    end
                } else {
                    8.0
                }
            })
            .fold(8.0, f64::max);
        if end.is_finite() {
            end.ceil() + 8.0
        } else {
            16.0
        }
    }

    fn clamp_view(&mut self, grid: Rect) {
        self.pixels_per_beat = self.pixels_per_beat.clamp(MIN_PPB, MAX_PPB);
        self.key_height = self.key_height.clamp(MIN_KEY_HEIGHT, MAX_KEY_HEIGHT);
        let max_scroll = (128.0 * self.key_height - grid.height()).max(0.0);
        self.scroll_y = self.scroll_y.clamp(0.0, max_scroll);
        let visible_beats = (grid.width() / self.pixels_per_beat) as f64;
        let max_left = (self.total_beats() - visible_beats).max(0.0);
        self.left_beat = self.left_beat.clamp(0.0, max_left);
    }

    fn default_note_length(&self) -> f64 {
        if self.last_length.is_finite() && self.last_length >= MIN_LENGTH {
            self.last_length
        } else if self.snap > 0.0 {
            self.snap.max(0.25)
        } else {
            DEFAULT_NOTE_LENGTH
        }
    }

    fn paint_step(&self) -> f64 {
        if self.snap > 0.0 {
            self.snap
        } else {
            self.default_note_length().max(MIN_LENGTH)
        }
    }

    fn snapped_press_beat(&self, beat: f64, bypass: bool) -> f64 {
        let beat = beat.max(0.0);
        if bypass || self.snap <= 0.0 {
            beat
        } else {
            snap_floor(beat, self.snap)
        }
    }

    fn snapped_cut_beat(&self, beat: f64, bypass: bool) -> f64 {
        let beat = beat.max(0.0);
        if bypass || self.snap <= 0.0 {
            beat
        } else {
            snap_round(beat, self.snap)
        }
    }
}

// ---- 纯函数：吸附、音高、命中测试 -----------------------------------------

fn is_black_key(key: u8) -> bool {
    matches!(key % 12, 1 | 3 | 6 | 8 | 10)
}

fn snap_label(snap: f64) -> &'static str {
    SNAP_OPTIONS
        .iter()
        .find(|(_, value)| (snap - *value).abs() < 1e-9)
        .map(|(label, _)| *label)
        .unwrap_or("1/16")
}

fn ruler_seek_beat(view: View, x: f32) -> f64 {
    view.beat_at(x).max(0.0)
}

/// 返回 (滑块宽度, 最大左拍)。内容不足一屏时滑块占满且不可滚动。
fn scrollbar_metrics(track: Rect, visible_beats: f64, total_beats: f64) -> (f32, f64) {
    let track_width = track.width().max(1.0);
    let visible = visible_beats.max(0.0);
    let total = total_beats.max(visible);
    let max_left = (total - visible).max(0.0);
    let thumb_width = if max_left <= 0.0 {
        track_width
    } else {
        let fraction = (visible / total).clamp(0.0, 1.0) as f32;
        (track_width * fraction)
            .max(SCROLLBAR_MIN_THUMB.min(track_width))
            .min(track_width)
    };
    (thumb_width, max_left)
}

fn scrollbar_thumb_rect(
    track: Rect,
    left_beat: f64,
    visible_beats: f64,
    total_beats: f64,
) -> Rect {
    let (thumb_width, max_left) = scrollbar_metrics(track, visible_beats, total_beats);
    let travel = (track.width() - thumb_width).max(0.0);
    let t = if max_left > 0.0 {
        (left_beat / max_left).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let x = track.left() + travel * t;
    Rect::from_min_max(
        Pos2::new(x, track.top()),
        Pos2::new(
            x + thumb_width,
            track.bottom().max(track.top() + 1.0),
        ),
    )
}

fn scrollbar_beat_at_x(
    track: Rect,
    x: f32,
    visible_beats: f64,
    total_beats: f64,
) -> f64 {
    let (thumb_width, max_left) = scrollbar_metrics(track, visible_beats, total_beats);
    if max_left <= 0.0 {
        return 0.0;
    }
    let travel = (track.width() - thumb_width).max(0.0);
    if travel <= 1e-3 {
        return 0.0;
    }
    let t = ((x - track.left() - thumb_width * 0.5) / travel).clamp(0.0, 1.0);
    (t as f64) * max_left
}

fn scrollbar_beat_from_drag(
    track: Rect,
    start_left: f64,
    dx: f32,
    visible_beats: f64,
    total_beats: f64,
) -> f64 {
    let (thumb_width, max_left) = scrollbar_metrics(track, visible_beats, total_beats);
    if max_left <= 0.0 {
        return 0.0;
    }
    let travel = (track.width() - thumb_width).max(0.0);
    if travel <= 1e-3 {
        return start_left.clamp(0.0, max_left);
    }
    (start_left + (dx / travel) as f64 * max_left).clamp(0.0, max_left)
}

/// 保持旧测试与默认行高的纵向拖拽换算。
#[cfg(test)]
fn key_from_vertical_drag(origin_key: u8, delta_y: f32) -> u8 {
    key_after_vertical_drag(origin_key, delta_y, KEY_HEIGHT)
}

fn key_after_vertical_drag(origin_key: u8, delta_y: f32, key_height: f32) -> u8 {
    let key_height = key_height.max(1.0);
    let semitones = (delta_y / key_height).round() as i16;
    (origin_key as i16 - semitones).clamp(0, 127) as u8
}

fn hit_test_note(notes: &[MidiNote], view: View, pos: Pos2, channel: u8) -> Option<usize> {
    notes
        .iter()
        .enumerate()
        .rev()
        .find(|(_, note)| note.channel == channel && view.note_rect(note).contains(pos))
        .map(|(index, _)| index)
}

fn note_edge_at(notes: &[MidiNote], view: View, pos: Pos2, channel: u8) -> Option<usize> {
    let index = hit_test_note(notes, view, pos, channel)?;
    let note = notes.get(index)?;
    let rect = view.note_rect(note);
    (pos.x >= rect.right() - NOTE_EDGE_SLOP).then_some(index)
}

// ---- 纯函数：音名与力度窗 --------------------------------------------------

fn note_name(key: u8) -> String {
    const NAMES: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    let name = NAMES.get((key % 12) as usize).copied().unwrap_or("C");
    format!("{name}{}", key as i32 / 12 - 1)
}

fn ghost_fill(color: Color32) -> Color32 {
    let alpha = (color.a() as f32 * 0.35) as u8;
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), alpha)
}

fn channel_color(midi_channel: u8) -> Color32 {
    note::PALETTE[midi_channel as usize % note::PALETTE.len()]
}

/// 活动通道音符使用全彩；其他通道按固定系数淡出。
fn note_color(base: Color32, velocity: u8, active: bool, hovered: bool) -> Color32 {
    let boost = 0.55 + (velocity as f32 / 127.0) * 0.65;
    let mut color = base.gamma_multiply(boost);
    if !active {
        color = color.gamma_multiply(INACTIVE_CHANNEL_DIM);
    }
    if hovered {
        color = color.gamma_multiply(1.18);
    }
    color
}

fn velocity_y(lane: Rect, velocity: u8) -> f32 {
    let top = lane.top() + 4.0;
    let bottom = lane.bottom() - 3.0;
    let value = velocity.clamp(1, 127) as f32 / 127.0;
    bottom - (bottom - top).max(1.0) * value
}

fn velocity_from_y(lane: Rect, y: f32) -> u8 {
    let top = lane.top() + 4.0;
    let bottom = lane.bottom() - 3.0;
    let t = ((bottom - y) / (bottom - top).max(1.0)).clamp(0.0, 1.0);
    (1.0 + t * 126.0).round().clamp(1.0, 127.0) as u8
}

fn velocity_bar_rects(
    notes: &[MidiNote],
    view: View,
    lane: Rect,
    channel: u8,
) -> Vec<(usize, Rect)> {
    if lane.height() < 4.0 {
        return Vec::new();
    }
    let mut groups: BTreeMap<i64, Vec<usize>> = BTreeMap::new();
    for (index, note) in notes.iter().enumerate() {
        if note.channel != channel {
            continue;
        }
        let x = view.x_of(note.start);
        if x < lane.left() - 8.0 || x > lane.right() + 8.0 {
            continue;
        }
        let cell = (note.start * 1_000_000.0).round() as i64;
        groups.entry(cell).or_default().push(index);
    }

    let mut bars = Vec::new();
    for indices in groups.values() {
        let count = indices.len() as f32;
        for (order, index) in indices.iter().enumerate() {
            let Some(note) = notes.get(*index) else {
                continue;
            };
            let offset = (order as f32 - (count - 1.0) * 0.5) * 4.0;
            let x = view.x_of(note.start) + offset;
            let top = velocity_y(lane, note.velocity);
            bars.push((
                *index,
                Rect::from_min_max(
                    Pos2::new(x - 3.0, top),
                    Pos2::new(x + 3.0, lane.bottom() - 3.0),
                ),
            ));
        }
    }
    bars
}

fn velocity_hit(bars: &[(usize, Rect)], pos: Pos2) -> Option<usize> {
    let mut best: Option<(usize, f32)> = None;
    for (index, rect) in bars {
        let distance = (rect.center().x - pos.x).abs();
        if distance <= 4.0 && best.is_none_or(|(_, best_distance)| distance < best_distance) {
            best = Some((*index, distance));
        }
    }
    best.map(|(index, _)| index)
}
