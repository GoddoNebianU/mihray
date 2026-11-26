//! FL Studio 风格钢琴卷帘。
//!
//! 结构：顶部工具栏 + 时间标尺 + 左侧钢琴键盘 + 音符网格 + 可调整高度的力度事件窗。
//! 交互全部在同一个 `Ui` 内手工布局与命中测试，不使用 `ScrollArea` 或逐音符控件。
//!
//! 撤销不变量：任何会修改音符列表/速度/PPQ 的操作，都必须先记录一份 `Snapshot`；
//! 拖动类操作在手势开始时保存快照，松开指针时若确实产生过修改才压入历史（一次手势 = 一步撤销）。

use crate::history::HistoryClock;
use eframe::egui::{
    self, Align, Align2, Color32, CursorIcon, FontId, Key, Modifiers, PointerButton, Pos2, Rect,
    Sense, Stroke, StrokeKind, Vec2,
};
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
/// 切开时丢弃的碎屑阈值（拍），1/64。
const SLIVER: f64 = 1.0 / 64.0;
const DEFAULT_NOTE_LENGTH: f64 = 1.0;

const PLAYHEAD_COLOR: Color32 = Color32::from_rgb(255, 90, 90);

const PANEL_BG: Color32 = Color32::from_rgb(0x15, 0x15, 0x19);
const GRID_BG: Color32 = Color32::from_rgb(0x1b, 0x1b, 0x1f);
const ROW_BLACK: Color32 = Color32::from_rgb(0x1e, 0x1e, 0x23);
const ROW_WHITE: Color32 = Color32::from_rgb(0x24, 0x24, 0x2a);
const RULER_BG: Color32 = Color32::from_rgb(0x2a, 0x2a, 0x31);
const RULER_TEXT: Color32 = Color32::from_rgb(0xb9, 0xb9, 0xc4);
const LANE_BG: Color32 = Color32::from_rgb(0x16, 0x16, 0x1a);
const SPLITTER_BG: Color32 = Color32::from_rgb(0x2d, 0x2d, 0x35);
const SPLITTER_HOVER: Color32 = Color32::from_rgb(0x3e, 0x3e, 0x4a);
const WHITE_KEY: Color32 = Color32::from_rgb(0xd8, 0xd8, 0xd8);
const BLACK_KEY: Color32 = Color32::from_rgb(0x2a, 0x2a, 0x2e);
const WHITE_KEY_TEXT: Color32 = Color32::from_rgb(0x33, 0x33, 0x33);
const BLACK_KEY_TEXT: Color32 = Color32::from_rgb(0xdd, 0xdd, 0xdd);

const ROW_LINE: Color32 = Color32::from_rgba_unmultiplied_const(255, 255, 255, 12);
const ROW_LINE_STRONG: Color32 = Color32::from_rgba_unmultiplied_const(255, 255, 255, 26);
const SUB_LINE: Color32 = Color32::from_rgba_unmultiplied_const(255, 255, 255, 9);
const BEAT_LINE: Color32 = Color32::from_rgba_unmultiplied_const(255, 255, 255, 19);
const BAR_LINE: Color32 = Color32::from_rgba_unmultiplied_const(255, 255, 255, 38);
const NOTE_BORDER: Color32 = Color32::from_rgb(12, 12, 16);

/// 按 MIDI 通道固定分配的 16 色调色板。同一通道的音符永远同色。
const CHANNEL_PALETTE: [Color32; 16] = [
    Color32::from_rgb(0x7a, 0x9c, 0xff),
    Color32::from_rgb(0xff, 0x8a, 0x5c),
    Color32::from_rgb(0x6d, 0xd4, 0x8a),
    Color32::from_rgb(0xe0, 0x6c, 0xc8),
    Color32::from_rgb(0xff, 0xd1, 0x66),
    Color32::from_rgb(0x59, 0xc9, 0xd6),
    Color32::from_rgb(0xff, 0x7b, 0x8f),
    Color32::from_rgb(0xa6, 0x8b, 0xff),
    Color32::from_rgb(0x8f, 0xc7, 0xff),
    Color32::from_rgb(0xff, 0xa6, 0x4d),
    Color32::from_rgb(0x9d, 0xe0, 0x6b),
    Color32::from_rgb(0xef, 0x8f, 0xb8),
    Color32::from_rgb(0x58, 0xd1, 0xa8),
    Color32::from_rgb(0xc9, 0x9b, 0x6a),
    Color32::from_rgb(0x86, 0xa8, 0xff),
    Color32::from_rgb(0xd0, 0xd0, 0xe0),
];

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
        if !ui.visuals().dark_mode {
            *ui.visuals_mut() = egui::Visuals::dark();
        }
        let full_area = ui.available_rect_before_wrap();
        ui.painter().rect_filled(full_area, 0.0, PANEL_BG);

        // ---- 工具栏第一行 ----
        ui.horizontal(|ui| {
            ui.strong(&self.name);
            ui.separator();
            if ui.button("▶ 播放场景").clicked() {
                action.play_scene = true;
            }
            if ui.button("关闭").clicked() {
                action.close = true;
            }
            ui.separator();
            let can_undo = self.undo_available;
            if ui
                .add_enabled(can_undo, egui::Button::new("撤销"))
                .clicked()
            {
                action.undo = true;
            }
            let can_redo = self.redo_available;
            if ui
                .add_enabled(can_redo, egui::Button::new("重做"))
                .clicked()
            {
                action.redo = true;
            }
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                ui.label(format!(
                    "{:.1} BPM · {} PPQ · {} 音符",
                    self.bpm,
                    self.ppq,
                    self.notes.len()
                ));
            });
        });

        // ---- 工具栏第二行（工具条） ----
        let mut fit_requested = false;
        ui.horizontal_wrapped(|ui| {
            for tool in ALL_TOOLS {
                let response = ui.selectable_label(self.tool == tool, tool.label());
                if response.clicked() {
                    self.tool = tool;
                }
                response.on_hover_text(tool.hint());
            }
            if !self.channels.is_empty() {
                ui.separator();
                ui.label("通道");
                let mut selected = self.selected_channel;
                let active_name = self
                    .active_channel()
                    .map(|channel| channel.name.clone())
                    .unwrap_or_else(|| format!("Ch {}", self.selected_channel + 1));
                egui::ComboBox::from_id_salt("piano-roll-channel")
                    .width(150.0)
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
                        .width(110.0)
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
            ui.label("吸附");
            egui::ComboBox::from_id_salt("piano-roll-snap")
                .width(74.0)
                .selected_text(snap_label(self.snap))
                .show_ui(ui, |ui| {
                    for (label, value) in SNAP_OPTIONS {
                        ui.selectable_value(&mut self.snap, value, label);
                    }
                });
            ui.separator();
            ui.label("水平");
            if ui.small_button("-").clicked() {
                self.pixels_per_beat = (self.pixels_per_beat / 1.25).clamp(MIN_PPB, MAX_PPB);
            }
            if ui.small_button("+").clicked() {
                self.pixels_per_beat = (self.pixels_per_beat * 1.25).clamp(MIN_PPB, MAX_PPB);
            }
            if ui.small_button("适配").clicked() {
                fit_requested = true;
            }
            ui.separator();
            ui.label("垂直");
            if ui.small_button("-").clicked() {
                self.key_height = (self.key_height / 1.2).clamp(MIN_KEY_HEIGHT, MAX_KEY_HEIGHT);
            }
            if ui.small_button("+").clicked() {
                self.key_height = (self.key_height * 1.2).clamp(MIN_KEY_HEIGHT, MAX_KEY_HEIGHT);
            }
            ui.separator();
            ui.toggle_value(&mut self.show_velocity, "力度窗")
                .on_hover_text("显示底部力度事件窗");
            ui.toggle_value(&mut self.show_ghosts, "幽灵")
                .on_hover_text("显示其他轨道/场景的音符作为参考");
            ui.separator();
            if ui.button("全选").clicked() {
                self.select_all();
            }
            if ui.button("取消").clicked() {
                self.clear_selection();
            }
        });

        // ---- 画布布局 ----
        let area = ui.available_rect_before_wrap();
        ui.allocate_rect(area, Sense::hover());
        if area.width() < 240.0 || area.height() < 180.0 {
            ui.painter().text(
                area.center(),
                Align2::CENTER_CENTER,
                "窗口太小，无法显示钢琴卷帘",
                FontId::proportional(13.0),
                Color32::from_gray(160),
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
        } else if over_keys || over_velocity {
            cursor = CursorIcon::PointingHand;
        } else if over_hscroll {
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

    // ---- 选择 -------------------------------------------------------------

    fn active_indices(&self) -> Vec<usize> {
        let mut indices: Vec<usize> = if self.selection.is_empty() {
            self.selected.into_iter().collect()
        } else {
            self.selection.clone()
        };
        indices.retain(|index| {
            self.notes
                .get(*index)
                .is_some_and(|note| note.channel == self.selected_channel)
        });
        indices.sort_unstable();
        indices.dedup();
        indices
    }

    /// 活动通道的全部音符索引（无选择时供“切开全部”使用）。
    fn active_channel_indices(&self) -> Vec<usize> {
        self.notes
            .iter()
            .enumerate()
            .filter(|(_, note)| note.channel == self.selected_channel)
            .map(|(index, _)| index)
            .collect()
    }

    fn set_selection(&mut self, selection: Vec<usize>) {
        let mut seen = vec![false; self.notes.len()];
        let mut filtered = Vec::with_capacity(selection.len());
        for index in selection {
            if let Some(slot) = seen.get_mut(index) {
                if !*slot {
                    *slot = true;
                    filtered.push(index);
                }
            }
        }
        self.selected = filtered.last().copied();
        self.selection = filtered;
    }

    fn clear_selection(&mut self) {
        self.selection.clear();
        self.selected = None;
    }

    fn select_all(&mut self) {
        let all: Vec<usize> = (0..self.notes.len()).collect();
        self.set_selection(all);
    }

    fn toggle_selection(&mut self, index: usize) {
        if index >= self.notes.len() {
            return;
        }
        if let Some(position) = self.selection.iter().position(|item| *item == index) {
            self.selection.remove(position);
        } else {
            self.selection.push(index);
        }
        self.selected = self.selection.last().copied();
    }

    // ---- 撤销/重做 --------------------------------------------------------

    fn undo(&mut self) -> bool {
        let current = self.snapshot();
        if let Some(snapshot) = self.history.undo(current) {
            self.restore_snapshot(snapshot);
            true
        } else {
            false
        }
    }

    fn redo(&mut self) -> bool {
        let current = self.snapshot();
        if let Some(snapshot) = self.history.redo(current) {
            self.restore_snapshot(snapshot);
            true
        } else {
            false
        }
    }

    fn cancel_gesture(&mut self) {
        self.gesture = None;
        self.gesture_snapshot = None;
        self.gesture_dirty = false;
        self.props = None;
    }

    fn begin_gesture(&mut self, gesture: Gesture) {
        self.gesture = Some(gesture);
        self.gesture_snapshot = Some(self.snapshot());
        self.gesture_dirty = false;
    }

    /// 结束手势：只有确实修改过才压入一份撤销快照。返回是否产生修改。
    fn end_gesture(&mut self) -> bool {
        let dirty = self.gesture_dirty;
        let snapshot = self.gesture_snapshot.take();
        self.gesture = None;
        self.gesture_dirty = false;
        let Some(snapshot) = snapshot else {
            return false;
        };
        if !dirty || self.snapshot_matches(&snapshot) {
            return false;
        }
        self.history.record(snapshot);
        true
    }

    fn snapshot_matches(&self, snapshot: &Snapshot) -> bool {
        self.ppq == snapshot.ppq && self.notes == snapshot.notes
    }

    // ---- 快捷键 -----------------------------------------------------------

    fn handle_shortcuts(&mut self, ui: &egui::Ui) -> bool {
        if ui.ctx().text_edit_focused() || self.gesture.is_some() || self.props.is_some() {
            return false;
        }

        let mut changed = false;

        for tool in ALL_TOOLS {
            let pressed = ui.input_mut(|input| input.consume_key(Modifiers::NONE, tool.shortcut()));
            if pressed {
                self.tool = tool;
            }
        }

        if ui.input_mut(|input| input.consume_key(Modifiers::CTRL, Key::A)) {
            self.select_all();
        }
        if ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape))
            || ui.input_mut(|input| input.consume_key(Modifiers::CTRL, Key::D))
        {
            self.clear_selection();
        }

        let delete_pressed = ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Delete))
            || ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Backspace));
        if delete_pressed {
            changed |= self.delete_selection();
        }

        if ui.input_mut(|input| input.consume_key(Modifiers::CTRL, Key::G)) {
            changed |= self.glue_selection();
        }
        if ui.input_mut(|input| input.consume_key(Modifiers::CTRL, Key::B)) {
            changed |= self.clone_selection();
        }
        if ui.input_mut(|input| input.consume_key(Modifiers::CTRL, Key::U)) {
            changed |= self.chop_selection();
        }
        if ui.input_mut(|input| input.consume_key(Modifiers::CTRL, Key::Q)) {
            changed |= self.quantize_selection();
        }

        let fine = 1.0 / 32.0;
        let step = if self.snap > 0.0 { self.snap } else { fine };
        let mut nudge: Option<(f64, i16)> = None;
        if ui.input_mut(|input| input.consume_key(Modifiers::ALT, Key::ArrowLeft)) {
            nudge = Some((-fine, 0));
        } else if ui.input_mut(|input| input.consume_key(Modifiers::ALT, Key::ArrowRight)) {
            nudge = Some((fine, 0));
        } else if ui.input_mut(|input| input.consume_key(Modifiers::SHIFT, Key::ArrowUp)) {
            nudge = Some((0.0, 12));
        } else if ui.input_mut(|input| input.consume_key(Modifiers::SHIFT, Key::ArrowDown)) {
            nudge = Some((0.0, -12));
        } else if ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::ArrowLeft)) {
            nudge = Some((-step, 0));
        } else if ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::ArrowRight)) {
            nudge = Some((step, 0));
        } else if ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::ArrowUp)) {
            nudge = Some((0.0, 1));
        } else if ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::ArrowDown)) {
            nudge = Some((0.0, -1));
        }
        if let Some((dx, dy)) = nudge {
            changed |= self.nudge_selection(dx, dy);
        }

        changed
    }

    fn delete_selection(&mut self) -> bool {
        let indices = self.active_indices();
        if indices.is_empty() {
            return false;
        }
        self.history.record(self.snapshot());
        for index in indices.into_iter().rev() {
            if index < self.notes.len() {
                self.notes.remove(index);
            }
        }
        self.clear_selection();
        true
    }

    fn nudge_selection(&mut self, dx: f64, dy: i16) -> bool {
        if dx == 0.0 && dy == 0 {
            return false;
        }
        let indices = self.active_indices();
        if indices.is_empty() {
            return false;
        }
        let min_start = indices
            .iter()
            .filter_map(|index| self.notes.get(*index).map(|note| note.start))
            .fold(f64::INFINITY, f64::min);
        let dx = if min_start.is_finite() {
            dx.max(-min_start)
        } else {
            dx
        };
        if dx == 0.0 && dy == 0 {
            return false;
        }

        let snapshot = self.snapshot();
        let mut moved = false;
        for index in indices {
            let Some(note) = self.notes.get_mut(index) else {
                continue;
            };
            let new_start = (note.start + dx).max(0.0);
            let new_key = (note.key as i32 + dy as i32).clamp(0, 127) as u8;
            if (new_start - note.start).abs() > 1e-9 {
                note.start = new_start;
                moved = true;
            }
            if new_key != note.key {
                note.key = new_key;
                moved = true;
            }
        }
        if moved {
            self.history.record(snapshot);
        }
        moved
    }

    fn glue_selection(&mut self) -> bool {
        let indices = self.active_indices();
        if indices.len() < 2 {
            return false;
        }
        let snapshot = self.snapshot();
        if glue_notes(&mut self.notes, &indices) {
            self.history.record(snapshot);
            self.clear_selection();
            true
        } else {
            false
        }
    }

    fn chop_selection(&mut self) -> bool {
        let mut indices = self.active_indices();
        if indices.is_empty() {
            indices = self.active_channel_indices();
        }
        if indices.is_empty() {
            return false;
        }
        let step = if self.snap > 0.0 { self.snap } else { 1.0 };
        let snapshot = self.snapshot();
        if chop_notes(&mut self.notes, &indices, step) {
            self.history.record(snapshot);
            self.clear_selection();
            true
        } else {
            false
        }
    }

    fn quantize_selection(&mut self) -> bool {
        if self.snap <= 0.0 {
            return false;
        }
        let indices = self.active_indices();
        if indices.is_empty() {
            return false;
        }
        let snapshot = self.snapshot();
        if quantize_notes(&mut self.notes, &indices, self.snap) {
            self.history.record(snapshot);
            true
        } else {
            false
        }
    }

    // ---- 滚轮与缩放 -------------------------------------------------------

    fn handle_wheel(
        &mut self,
        ui: &egui::Ui,
        zones: &Zones,
        keys_response: &egui::Response,
        velocity_response: &egui::Response,
    ) {
        if self.gesture.is_some() || self.props.is_some() {
            return;
        }
        let over_grid = ui.rect_contains_pointer(zones.grid);
        let over_keys = keys_response.contains_pointer();
        let over_velocity = self.show_velocity && velocity_response.contains_pointer();
        if !(over_grid || over_keys || over_velocity) {
            return;
        }

        let (smooth_scroll, zoom_delta, modifiers) =
            ui.input(|i| (i.smooth_scroll_delta, i.zoom_delta(), i.modifiers));
        let ctrl = modifiers.ctrl || modifiers.command;

        // egui 0.35 在按住缩放修饰键（Ctrl）时会把滚轮折算进 `zoom_delta`，
        // 这里再换算回“滚轮点数”，从而沿用统一的 1.1^(delta/40) 缩放曲线。
        let amount = if ctrl && (zoom_delta - 1.0).abs() > 1e-4 {
            zoom_delta.ln() * 200.0
        } else {
            smooth_scroll.x + smooth_scroll.y
        };
        if !amount.is_finite() || amount.abs() < 0.01 {
            return;
        }
        let factor = 1.1f32.powf(amount / 40.0);

        let hover = ui.input(|i| i.pointer.hover_pos());
        let anchor = hover.unwrap_or_else(|| zones.grid.center());
        let x = anchor.x.clamp(zones.grid.left(), zones.grid.right());
        let y = anchor.y.clamp(zones.grid.top(), zones.grid.bottom());

        if ctrl && modifiers.shift {
            // 垂直缩放：保持指针下的音高不动。
            let anchor_key =
                127.0 - (y - zones.grid.top() + self.scroll_y) / self.key_height.max(1.0);
            self.key_height = (self.key_height * factor).clamp(MIN_KEY_HEIGHT, MAX_KEY_HEIGHT);
            self.scroll_y = (127.0 - anchor_key) * self.key_height - (y - zones.grid.top());
        } else if ctrl {
            // 水平缩放：保持指针下的拍位置不动。
            let anchor_beat =
                self.left_beat + ((x - zones.grid.left()) / self.pixels_per_beat) as f64;
            self.pixels_per_beat = (self.pixels_per_beat * factor).clamp(MIN_PPB, MAX_PPB);
            self.left_beat = anchor_beat - ((x - zones.grid.left()) / self.pixels_per_beat) as f64;
        } else if modifiers.shift {
            // Shift+滚轮：横向平移（egui 会把 Shift 滚轮折算到 x 轴）。
            self.left_beat -= amount as f64 / self.pixels_per_beat as f64;
        } else {
            // 普通滚轮：纵向平移；触控板的横向滚动同样用于横向平移。
            self.scroll_y -= smooth_scroll.y;
            self.left_beat -= smooth_scroll.x as f64 / self.pixels_per_beat as f64;
        }

        self.clamp_view(zones.grid);
        ui.input_mut(|input| input.smooth_scroll_delta = Vec2::ZERO);
    }

    // ---- 指针手势 ---------------------------------------------------------

    fn press_scrollbar(&mut self, view: View, track: Rect, pos: Pos2) -> Gesture {
        let visible_beats = (view.grid.width() / view.ppb) as f64;
        let total_beats = self.total_beats();
        let thumb = scrollbar_thumb_rect(track, self.left_beat, visible_beats, total_beats);
        if !thumb.contains(pos) {
            self.left_beat =
                scrollbar_beat_at_x(track, pos.x, visible_beats, total_beats);
            self.clamp_view(view.grid);
        }
        Gesture::Scrollbar {
            start_left: self.left_beat,
            press_x: pos.x,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn handle_pointer(
        &mut self,
        ui: &egui::Ui,
        zones: Zones,
        view: View,
        grid_response: &egui::Response,
        splitter_response: &egui::Response,
    ) -> bool {
        if self.props.is_some() {
            return false;
        }
        let pointer = ui.input(|i| PointerFrame {
            primary_pressed: i.pointer.primary_pressed(),
            primary_released: i.pointer.primary_released(),
            primary_down: i.pointer.primary_down(),
            secondary_pressed: i.pointer.secondary_pressed(),
            secondary_down: i.pointer.secondary_down(),
            secondary_released: i.pointer.secondary_released(),
            middle_pressed: i.pointer.button_pressed(PointerButton::Middle),
            middle_released: i.pointer.button_released(PointerButton::Middle),
            middle_down: i.pointer.middle_down(),
            press_pos: i.pointer.press_origin(),
            hover_pos: i.pointer.hover_pos(),
            interact_pos: i.pointer.interact_pos(),
            modifiers: i.modifiers,
            time: i.time,
        });

        if held_key_should_release(
            self.held_key.is_some(),
            pointer.primary_down,
            ui.input(|i| i.focused),
        ) {
            self.release_held_key();
        }

        let mut changed = false;
        let over_grid = ui.rect_contains_pointer(zones.grid);
        let over_keys = ui.rect_contains_pointer(zones.keys);
        let over_velocity = self.show_velocity && ui.rect_contains_pointer(zones.velocity);
        let over_area = ui.rect_contains_pointer(zones.area);
        let over_splitter = self.show_velocity && ui.rect_contains_pointer(zones.splitter);
        let over_hscroll = ui.rect_contains_pointer(zones.hscroll);

        // 1. 继续上一帧的手势。
        let mut gesture = self.gesture.take();
        if let Some(current) = gesture.take() {
            let (next, step_changed) =
                self.step_gesture(current, &pointer, view, zones.velocity, zones.hscroll);
            changed |= step_changed;
            gesture = next;
        }

        // 2. 中键平移。
        if gesture.is_none() && pointer.middle_pressed {
            if let Some(pos) = pointer.press_pos {
                if over_area && zones.area.contains(pos) {
                    self.begin_gesture(Gesture::Pan { last_pos: pos });
                    gesture = self.gesture.take();
                }
            }
        }

        // 3. 主键按下（按区域分发）。
        if gesture.is_none() && pointer.primary_pressed {
            if let Some(pos) = pointer.press_pos {
                if over_grid && zones.grid.contains(pos) {
                    self.press_grid(view, pos, &pointer);
                    gesture = self.gesture.take();
                } else if over_keys && zones.keys.contains(pos) {
                    self.press_key(view, pos, pointer.time);
                } else if over_velocity && zones.velocity.contains(pos) {
                    changed |= self.press_velocity(view, zones.velocity, pos, &pointer);
                    gesture = self.gesture.take();
                } else if over_hscroll && zones.hscroll.contains(pos) {
                    let scroll =
                        self.press_scrollbar(view, zones.hscroll, pos);
                    self.begin_gesture(scroll);
                    gesture = self.gesture.take();
                }
            }
        }

        // 4. 右键：按住拖动即为“画笔橡皮”，整个按住过程算一步撤销。
        if gesture.is_none() && pointer.secondary_pressed {
            if let Some(pos) = pointer.press_pos {
                if over_grid && zones.grid.contains(pos) {
                    self.begin_gesture(Gesture::Erase);
                    if self.erase_at(view, pos) {
                        self.gesture_dirty = true;
                    } else {
                        self.clear_selection();
                    }
                    gesture = self.gesture.take();
                }
            }
        }

        // 5. 快速点击（按下与松开落在同一帧）也要立刻结算。
        if let Some(current) = gesture.take() {
            let button_down = match &current {
                Gesture::Pan { .. } => pointer.middle_down,
                Gesture::Erase => pointer.secondary_down,
                _ => pointer.primary_down,
            };
            if button_down {
                gesture = Some(current);
            } else {
                let (next, step_changed) =
                    self.step_gesture(current, &pointer, view, zones.velocity, zones.hscroll);
                changed |= step_changed;
                gesture = next;
            }
        }

        // 6. 双击音符：打开属性窗口。
        if grid_response.double_clicked() {
            let pos = pointer.interact_pos.or(pointer.hover_pos);
            if let Some(pos) = pos {
                if zones.grid.contains(pos) {
                    if let Some(index) = hit_test_note(&self.notes, view, pos, self.selected_channel) {
                        self.open_props(index, pos);
                    }
                }
            }
        }

        self.gesture = gesture;

        // 7. 力度窗分隔条（本身不算编辑手势）。
        if self.show_velocity && splitter_response.dragged_by(PointerButton::Primary) {
            let max_h = (zones.area.height() * MAX_VELOCITY_FRACTION).max(MIN_VELOCITY_H);
            self.velocity_height = (self.velocity_height - splitter_response.drag_delta().y)
                .clamp(MIN_VELOCITY_H, max_h);
        }

        if over_splitter {
            ui.ctx().set_cursor_icon(CursorIcon::ResizeVertical);
        }

        changed
    }

    fn step_gesture(
        &mut self,
        mut gesture: Gesture,
        pointer: &PointerFrame,
        view: View,
        velocity_lane: Rect,
        scroll_track: Rect,
    ) -> (Option<Gesture>, bool) {
        let pos = pointer.interact_pos.or(pointer.hover_pos);
        let modifiers = pointer.modifiers;
        let should_release = match &gesture {
            Gesture::Pan { .. } => pointer.middle_released || !pointer.middle_down,
            Gesture::Erase => pointer.secondary_released || !pointer.secondary_down,
            _ => pointer.primary_released || !pointer.primary_down,
        };

        match &mut gesture {
            Gesture::Pan { last_pos } => {
                if let Some(pos) = pos {
                    let delta = pos - *last_pos;
                    *last_pos = pos;
                    self.left_beat -= delta.x as f64 / self.pixels_per_beat as f64;
                    self.scroll_y -= delta.y;
                    self.clamp_view(view.grid);
                }
            }
            Gesture::Create {
                index,
                start,
                initial_length,
            } => {
                if let Some(pos) = pos {
                    if let Some(note) = self.notes.get_mut(*index) {
                        let raw = view.beat_at(pos.x) - *start;
                        let length = if raw <= *initial_length {
                            *initial_length
                        } else if modifiers.alt || self.snap <= 0.0 {
                            raw
                        } else {
                            snap_ceil(raw, self.snap).max(*initial_length)
                        }
                        .max(MIN_LENGTH);
                        if (note.length - length).abs() > 1e-9 {
                            note.length = length;
                            self.gesture_dirty = true;
                        }
                        self.last_length = length;
                    }
                }
            }
            Gesture::Move {
                press_x,
                press_y,
                originals,
            } => {
                if let Some(pos) = pos {
                    let raw = (pos.x - *press_x) as f64 / view.ppb as f64;
                    let mut delta = if modifiers.alt || self.snap <= 0.0 {
                        raw
                    } else {
                        snap_delta_round(raw, self.snap)
                    };
                    let min_start = originals
                        .iter()
                        .map(|(_, start, _)| *start)
                        .fold(f64::INFINITY, f64::min);
                    if min_start.is_finite() {
                        delta = delta.max(-min_start);
                    }
                    let mut pitch_changes: Vec<(u8, u8)> = Vec::new();
                    for (index, start, key) in originals.iter() {
                        let Some(note) = self.notes.get_mut(*index) else {
                            continue;
                        };
                        let new_start = (*start + delta).max(0.0);
                        let new_key =
                            key_after_vertical_drag(*key, pos.y - *press_y, view.key_height);
                        if new_key != note.key {
                            pitch_changes.push((new_key, note.velocity));
                        }
                        if (new_start - note.start).abs() > 1e-9 || new_key != note.key {
                            note.start = new_start;
                            note.key = new_key;
                            self.gesture_dirty = true;
                        }
                    }
                    for (key, velocity) in pitch_changes {
                        self.emit_preview(key, velocity, pointer.time);
                    }
                }
            }
            Gesture::Scrollbar {
                start_left,
                press_x,
            } => {
                if let Some(pos) = pos {
                    let visible_beats = (view.grid.width() / view.ppb) as f64;
                    self.left_beat = scrollbar_beat_from_drag(
                        scroll_track,
                        *start_left,
                        pos.x - *press_x,
                        visible_beats,
                        self.total_beats(),
                    );
                    self.clamp_view(view.grid);
                }
            }
            Gesture::Resize { press_x, originals } => {
                if let Some(pos) = pos {
                    let raw = (pos.x - *press_x) as f64 / view.ppb as f64;
                    let delta = if modifiers.alt || self.snap <= 0.0 {
                        raw
                    } else {
                        snap_delta_round(raw, self.snap)
                    };
                    for (index, start, length) in originals.iter() {
                        let Some(note) = self.notes.get_mut(*index) else {
                            continue;
                        };
                        let end = (*start + *length + delta).max(*start + MIN_LENGTH);
                        let new_length = end - *start;
                        if (new_length - note.length).abs() > 1e-9 {
                            note.length = new_length;
                            self.gesture_dirty = true;
                        }
                        self.last_length = new_length;
                    }
                }
            }
            Gesture::Marquee { origin, base } => {
                if let Some(pos) = pos {
                    let rect = Rect::from_two_pos(*origin, pos).intersect(view.grid);
                    let channel = self.selected_channel;
                    let mut selection = base.clone();
                    for (index, note) in self.notes.iter().enumerate() {
                        if note.channel == channel
                            && view.note_rect(note).intersects(rect)
                            && !selection.contains(&index)
                        {
                            selection.push(index);
                        }
                    }
                    self.set_selection(selection);
                }
            }
            Gesture::Paint {
                last_key,
                last_cell,
            } => {
                if let Some(pos) = pos {
                    let key = view.key_at(pos.y).clamp(0, 127);
                    let step = self.paint_step();
                    let cell = (view.beat_at(pos.x) / step).floor() as i64;
                    let start = (cell as f64 * step).max(0.0);
                    if cell != *last_cell && key == *last_key {
                        self.stamp_note(key as u8, start, pointer.time);
                    } else if key != *last_key {
                        let (low, high) = if key < *last_key {
                            (key, *last_key)
                        } else {
                            (*last_key, key)
                        };
                        for painted in low..=high {
                            self.stamp_note(painted as u8, start, pointer.time);
                        }
                    }
                    *last_key = key;
                    *last_cell = cell;
                }
            }
            Gesture::Delete => {
                if let Some(pos) = pos {
                    if let Some(index) = hit_test_note(&self.notes, view, pos, self.selected_channel) {
                        if self.delete_note_at(index) {
                            self.gesture_dirty = true;
                        }
                    }
                }
            }
            Gesture::Erase => {
                if let Some(pos) = pos {
                    if view.grid.contains(pos) && self.erase_at(view, pos) {
                        self.gesture_dirty = true;
                    }
                }
            }
            Gesture::Slice { beat } => {
                if let Some(pos) = pos {
                    *beat = self.snapped_cut_beat(view.beat_at(pos.x), modifiers.alt);
                }
                if should_release && slice_notes(&mut self.notes, *beat) {
                    self.clear_selection();
                    self.gesture_dirty = true;
                }
            }
            Gesture::Velocity { targets, sweep } => {
                if let Some(pos) = pos {
                    let value = velocity_from_y(velocity_lane, pos.y);
                    if *sweep {
                        let bars = velocity_bar_rects(
                            &self.notes,
                            view,
                            velocity_lane,
                            self.selected_channel,
                        );
                        if let Some(index) = velocity_hit(&bars, pos) {
                            self.set_note_velocity(index, value);
                        }
                    } else {
                        for index in targets.iter() {
                            self.set_note_velocity(*index, value);
                        }
                    }
                }
            }
        }

        if should_release {
            let changed = self.end_gesture();
            (None, changed)
        } else {
            (Some(gesture), false)
        }
    }

    fn press_grid(&mut self, view: View, pos: Pos2, pointer: &PointerFrame) {
        let bypass = pointer.modifiers.alt;
        let key = view.key_at(pos.y).clamp(0, 127) as u8;
        let hit = hit_test_note(&self.notes, view, pos, self.selected_channel);

        match self.tool {
            Tool::Draw => {
                if let Some(index) = hit {
                    if pointer.modifiers.ctrl || pointer.modifiers.command || pointer.modifiers.shift {
                        self.toggle_selection(index);
                        return;
                    }
                    if let Some(note) = self.notes.get(index) {
                        self.last_length = note.length;
                    }
                    if !self.selection.contains(&index) {
                        self.set_selection(vec![index]);
                    }
                    if note_edge_at(&self.notes, view, pos, self.selected_channel).is_some() {
                        self.begin_resize(pos);
                    } else {
                        self.begin_move(pos);
                    }
                } else {
                    let start = self.snapped_press_beat(view.beat_at(pos.x), bypass);
                    let length = self.default_note_length();
                    self.begin_gesture(Gesture::Create {
                        index: usize::MAX,
                        start,
                        initial_length: length,
                    });
                    let index = self.notes.len();
                    self.notes.push(MidiNote {
                        channel: self.selected_channel,
                        key,
                        velocity: 100,
                        start,
                        length,
                    });
                    if let Some(Gesture::Create {
                        index: gesture_index,
                        ..
                    }) = &mut self.gesture
                    {
                        *gesture_index = index;
                    }
                    self.set_selection(vec![index]);
                    self.last_length = length;
                    self.gesture_dirty = true;
                    self.emit_preview(key, 100, pointer.time);
                }
            }
            Tool::Paint => {
                if pointer.modifiers.ctrl || pointer.modifiers.command {
                    if let Some(index) = hit {
                        self.set_selection(vec![index]);
                    }
                    return;
                }
                let step = self.paint_step();
                let cell = (view.beat_at(pos.x) / step).floor() as i64;
                self.begin_gesture(Gesture::Paint {
                    last_key: key as i32,
                    last_cell: cell,
                });
                self.stamp_note(key, (cell as f64 * step).max(0.0), pointer.time);
            }
            Tool::Select => {
                if let Some(index) = hit {
                    if pointer.modifiers.ctrl || pointer.modifiers.shift {
                        self.toggle_selection(index);
                    } else {
                        if !self.selection.contains(&index) {
                            self.set_selection(vec![index]);
                        }
                        self.begin_move(pos);
                    }
                } else {
                    let base = if pointer.modifiers.shift {
                        self.selection.clone()
                    } else {
                        Vec::new()
                    };
                    if !pointer.modifiers.shift {
                        self.clear_selection();
                    }
                    self.begin_gesture(Gesture::Marquee { origin: pos, base });
                }
            }
            Tool::Delete => {
                self.begin_gesture(Gesture::Delete);
                if let Some(index) = hit {
                    if self.delete_note_at(index) {
                        self.gesture_dirty = true;
                    }
                }
            }
            Tool::Slice => {
                let beat = self.snapped_cut_beat(view.beat_at(pos.x), bypass);
                self.begin_gesture(Gesture::Slice { beat });
            }
        }
    }

    fn begin_move(&mut self, pos: Pos2) {
        let channel = self.selected_channel;
        let originals: Vec<(usize, f64, u8)> = self
            .selection
            .iter()
            .filter_map(|index| {
                self.notes
                    .get(*index)
                    .filter(|note| note.channel == channel)
                    .map(|note| (*index, note.start, note.key))
            })
            .collect();
        if originals.is_empty() {
            return;
        }
        self.begin_gesture(Gesture::Move {
            press_x: pos.x,
            press_y: pos.y,
            originals,
        });
    }

    fn begin_resize(&mut self, pos: Pos2) {
        let channel = self.selected_channel;
        let originals: Vec<(usize, f64, f64)> = self
            .selection
            .iter()
            .filter_map(|index| {
                self.notes
                    .get(*index)
                    .filter(|note| note.channel == channel)
                    .map(|note| (*index, note.start, note.length))
            })
            .collect();
        if originals.is_empty() {
            return;
        }
        self.begin_gesture(Gesture::Resize {
            press_x: pos.x,
            originals,
        });
    }

    /// Ctrl+B：复制当前选择，副本原地叠放并成为新的选择。
    fn clone_selection(&mut self) -> bool {
        let indices = self.active_indices();
        if indices.is_empty() {
            return false;
        }
        let copies: Vec<MidiNote> = indices
            .iter()
            .filter_map(|index| self.notes.get(*index).cloned())
            .collect();
        if copies.is_empty() {
            return false;
        }
        self.history.record(self.snapshot());
        let first = self.notes.len();
        self.notes.extend(copies);
        self.set_selection((first..self.notes.len()).collect());
        true
    }

    fn release_held_key(&mut self) -> bool {
        let Some(key) = self.held_key.take() else {
            return false;
        };
        self.preview_off_queue.push(key);
        self.last_preview = None;
        true
    }

    fn press_key(&mut self, view: View, pos: Pos2, time: f64) {
        let key = view.key_at(pos.y).clamp(0, 127) as u8;
        if let Some(previous) = self.held_key.take() {
            self.preview_off_queue.push(previous);
        }
        self.held_key = Some(key);
        self.last_key = key;
        self.key_flash = Some((key, time + 0.18));
        let velocity = self
            .notes
            .iter()
            .rev()
            .find(|note| note.key == key && note.channel == self.selected_channel)
            .map(|note| note.velocity)
            .unwrap_or(100);
        self.last_preview = None;
        self.preview_queue.push(PreviewNote {
            key,
            velocity: velocity.clamp(1, 127),
            sustained: true,
        });
    }

    fn press_velocity(
        &mut self,
        view: View,
        lane: Rect,
        pos: Pos2,
        pointer: &PointerFrame,
    ) -> bool {
        let bars = velocity_bar_rects(&self.notes, view, lane, self.selected_channel);
        let Some(index) = velocity_hit(&bars, pos) else {
            return false;
        };

        if pointer.modifiers.alt {
            let snapshot = self.snapshot();
            let changed = if let Some(note) = self.notes.get_mut(index) {
                if note.velocity != 100 {
                    note.velocity = 100;
                    true
                } else {
                    false
                }
            } else {
                false
            };
            if changed {
                self.history.record(snapshot);
            }
            return changed;
        }

        let targets = if self.selection.contains(&index) {
            self.selection.clone()
        } else {
            vec![index]
        };
        self.begin_gesture(Gesture::Velocity {
            targets,
            sweep: pointer.modifiers.shift,
        });
        self.apply_velocity_to_targets(lane, pos.y);
        false
    }

    fn apply_velocity_to_targets(&mut self, lane: Rect, y: f32) {
        let value = velocity_from_y(lane, y);
        let targets = match &self.gesture {
            Some(Gesture::Velocity { targets, .. }) => targets.clone(),
            _ => return,
        };
        for index in targets {
            self.set_note_velocity(index, value);
        }
    }

    /// 删除活动通道中命中 `pos` 的所有音符；返回是否删除了内容。
    ///
    /// 撤销快照由持有手势的 `begin_gesture`/`end_gesture` 统一管理，
    /// 因此整次按住拖动只产生一步撤销。
    fn erase_at(&mut self, view: View, pos: Pos2) -> bool {
        let channel = self.selected_channel;
        let indices: Vec<usize> = self
            .notes
            .iter()
            .enumerate()
            .filter(|(_, note)| note.channel == channel && view.note_rect(note).contains(pos))
            .map(|(index, _)| index)
            .collect();
        if indices.is_empty() {
            return false;
        }
        for index in indices.into_iter().rev() {
            if index < self.notes.len() {
                self.notes.remove(index);
            }
        }
        self.clear_selection();
        true
    }

    fn delete_note_at(&mut self, index: usize) -> bool {
        if index >= self.notes.len() {
            return false;
        }
        self.notes.remove(index);
        self.clear_selection();
        true
    }

    fn stamp_note(&mut self, key: u8, start: f64, time: f64) -> bool {
        let start = start.max(0.0);
        if self
            .notes
            .iter()
            .any(|note| note.key == key && (note.start - start).abs() < 1e-6)
        {
            return false;
        }
        let length = if self.snap > 0.0 {
            self.snap
        } else {
            self.default_note_length()
        }
        .max(MIN_LENGTH);
        self.notes.push(MidiNote {
            channel: self.selected_channel,
            key,
            velocity: 100,
            start,
            length,
        });
        self.gesture_dirty = true;
        self.emit_preview(key, 100, time);
        true
    }

    fn emit_preview(&mut self, key: u8, velocity: u8, time: f64) {
        if let Some((last_key, last_time)) = self.last_preview {
            if last_key == key && (time - last_time) < PREVIEW_REPEAT_SECONDS {
                return;
            }
        }
        self.last_preview = Some((key, time));
        self.preview_queue.push(PreviewNote {
            key,
            velocity: velocity.clamp(1, 127),
            sustained: false,
        });
    }

    fn set_note_velocity(&mut self, index: usize, velocity: u8) {
        if let Some(note) = self.notes.get_mut(index) {
            let velocity = velocity.clamp(1, 127);
            if note.velocity != velocity {
                note.velocity = velocity;
                self.gesture_dirty = true;
            }
        }
    }

    fn open_props(&mut self, index: usize, pos: Pos2) {
        if self.notes.get(index).is_none() {
            return;
        }
        self.set_selection(vec![index]);
        self.props = Some(NoteProps {
            index,
            snapshot: self.snapshot(),
            recorded: false,
            anchor: pos + Vec2::new(14.0, 10.0),
        });
    }

    fn show_props_window(&mut self, ctx: &egui::Context) -> bool {
        let Some(mut props) = self.props.take() else {
            return false;
        };
        let mut open = true;
        let mut close_requested = false;
        let mut edited = false;

        egui::Window::new("音符属性")
            .id(egui::Id::new("mihray-note-props"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_pos(props.anchor)
            .show(ctx, |ui| {
                let Some(note) = self.notes.get_mut(props.index) else {
                    close_requested = true;
                    return;
                };
                egui::Grid::new("mihray-note-props-grid")
                    .num_columns(2)
                    .spacing([10.0, 6.0])
                    .show(ui, |ui| {
                        ui.label("音高");
                        let mut key = note.key as i32;
                        if ui
                            .add(egui::DragValue::new(&mut key).range(0..=127).speed(0.2))
                            .changed()
                        {
                            note.key = key.clamp(0, 127) as u8;
                            edited = true;
                        }
                        ui.end_row();

                        ui.label("起点（拍）");
                        let mut start = note.start;
                        if ui
                            .add(
                                egui::DragValue::new(&mut start)
                                    .range(0.0..=1_000_000.0)
                                    .speed(0.01),
                            )
                            .changed()
                        {
                            note.start = start.max(0.0);
                            edited = true;
                        }
                        ui.end_row();

                        ui.label("长度（拍）");
                        let mut length = note.length;
                        if ui
                            .add(
                                egui::DragValue::new(&mut length)
                                    .range(0.001..=1_000_000.0)
                                    .speed(0.01),
                            )
                            .changed()
                        {
                            note.length = length.max(0.001);
                            edited = true;
                        }
                        ui.end_row();

                        ui.label("力度");
                        let mut velocity = note.velocity as i32;
                        if ui
                            .add(
                                egui::DragValue::new(&mut velocity)
                                    .range(1..=127)
                                    .speed(0.5),
                            )
                            .changed()
                        {
                            note.velocity = velocity.clamp(1, 127) as u8;
                            edited = true;
                        }
                        ui.end_row();
                    });
                if ui.button("关闭").clicked() {
                    close_requested = true;
                }
            });

        if edited {
            if !props.recorded {
                self.history.record(props.snapshot.clone());
                props.recorded = true;
            }
            if let Some(note) = self.notes.get(props.index) {
                self.last_length = note.length;
            }
        }

        if !open || close_requested {
            self.clear_selection();
        } else {
            self.props = Some(props);
        }

        edited
    }

    // ---- 绘制 -------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    fn paint_canvas(
        &self,
        ui: &egui::Ui,
        zones: &Zones,
        view: View,
        ghosts: &[GhostNote],
        playhead_beats: f64,
        hover_pos: Option<Pos2>,
        hovered_note: Option<usize>,
        hover_key: Option<i32>,
        hovered_velocity: Option<usize>,
        velocity_bars: &[(usize, Rect)],
        now: f64,
    ) {
        ui.painter().rect_filled(zones.area, 0.0, PANEL_BG);
        self.paint_ruler(ui, zones, view, playhead_beats);
        self.paint_grid(ui, zones, view, hover_key, ghosts);
        self.paint_notes(ui, zones, view, hovered_note, hover_pos);
        self.paint_playhead(ui, zones, view, playhead_beats);
        self.paint_keys(ui, zones, view, hover_pos, now);
        self.paint_splitter(ui, zones);
        self.paint_velocity_lane(ui, zones, velocity_bars, hovered_velocity);
        self.paint_hscroll(ui, zones, view);
        self.paint_overlays(ui, zones, view, hover_pos, hovered_note);
    }

    fn paint_hscroll(&self, ui: &egui::Ui, zones: &Zones, view: View) {
        let painter = ui.painter().with_clip_rect(zones.hscroll);
        painter.rect_filled(zones.hscroll, 0.0, PANEL_BG);
        let track = Rect::from_min_max(
            Pos2::new(zones.hscroll.left(), zones.hscroll.top() + 3.0),
            Pos2::new(zones.hscroll.right(), zones.hscroll.bottom() - 3.0),
        );
        painter.rect_filled(track, 0.0, LANE_BG);
        painter.rect_stroke(
            track,
            0.0,
            Stroke::new(1.0, Color32::from_rgb(0x10, 0x10, 0x14)),
            StrokeKind::Inside,
        );

        let visible_beats = (view.grid.width() / view.ppb) as f64;
        let thumb = scrollbar_thumb_rect(track, self.left_beat, visible_beats, self.total_beats());
        let hovered = ui.rect_contains_pointer(zones.hscroll);
        let dragging = matches!(self.gesture, Some(Gesture::Scrollbar { .. }));
        let fill = if dragging || hovered {
            SPLITTER_HOVER
        } else {
            Color32::from_rgb(0x4a, 0x4a, 0x58)
        };
        painter.rect_filled(thumb, 0.0, fill);
    }

    fn paint_ruler(&self, ui: &egui::Ui, zones: &Zones, view: View, playhead_beats: f64) {
        let painter = ui.painter().with_clip_rect(zones.ruler);
        painter.rect_filled(zones.ruler, 0.0, RULER_BG);
        painter.line_segment(
            [zones.ruler.left_bottom(), zones.ruler.right_bottom()],
            Stroke::new(1.0, Color32::from_rgb(0x3a, 0x3a, 0x44)),
        );

        let visible_beats = (view.grid.width() / view.ppb) as f64;
        let first_beat = view.left_beat.floor() as i64;
        let last_beat = (view.left_beat + visible_beats).ceil() as i64;
        let bar_px = view.ppb * 4.0;
        let label_stride = ((28.0 / bar_px).ceil() as i64).max(1);

        let mut beat = first_beat.max(0);
        let mut guard = 0;
        while beat <= last_beat && guard < 5000 {
            let x = view.x_of(beat as f64);
            if x >= zones.ruler.left() - 1.0 && x <= zones.ruler.right() + 1.0 {
                let is_bar = beat.rem_euclid(4) == 0;
                let tick_h = if is_bar { 8.0 } else { 3.0 };
                let color = if is_bar {
                    Color32::from_gray(150)
                } else {
                    Color32::from_gray(90)
                };
                painter.line_segment(
                    [
                        Pos2::new(x, zones.ruler.bottom() - tick_h),
                        Pos2::new(x, zones.ruler.bottom() - 1.0),
                    ],
                    Stroke::new(1.0, color),
                );
                if is_bar && (beat / 4).rem_euclid(label_stride) == 0 {
                    painter.text(
                        Pos2::new(x + 4.0, zones.ruler.top() + 3.0),
                        Align2::LEFT_TOP,
                        format!("{}", beat / 4 + 1),
                        FontId::proportional(10.0),
                        RULER_TEXT,
                    );
                }
            }
            beat += 1;
            guard += 1;
        }

        if playhead_beats.is_finite() {
            let x = view.x_of(playhead_beats);
            if x >= zones.ruler.left() && x <= zones.ruler.right() {
                painter.line_segment(
                    [
                        Pos2::new(x, zones.ruler.bottom() - 8.0),
                        Pos2::new(x, zones.ruler.bottom()),
                    ],
                    Stroke::new(2.0, PLAYHEAD_COLOR),
                );
            }
        }
    }

    fn paint_grid(
        &self,
        ui: &egui::Ui,
        zones: &Zones,
        view: View,
        hover_key: Option<i32>,
        ghosts: &[GhostNote],
    ) {
        let painter = ui.painter().with_clip_rect(zones.grid);
        painter.rect_filled(zones.grid, 0.0, GRID_BG);

        // 可见音高行（128 键从下往上编号）。
        let low_key = view.key_at(zones.grid.bottom()).clamp(0, 127);
        let high_key = view.key_at(zones.grid.top()).clamp(0, 127);
        let mut key = high_key;
        while key >= low_key {
            let top = view.row_top(key);
            let row = Rect::from_min_size(
                Pos2::new(zones.grid.left(), top),
                Vec2::new(zones.grid.width(), view.key_height),
            );
            let black = is_black_key(key as u8);
            let mut fill = if black { ROW_BLACK } else { ROW_WHITE };
            if hover_key == Some(key) {
                fill = fill.gamma_multiply(1.22);
            }
            painter.rect_filled(row, 0.0, fill);

            let strong = key.rem_euclid(12) == 0 || key.rem_euclid(12) == 5;
            painter.line_segment(
                [row.left_bottom(), row.right_bottom()],
                Stroke::new(1.0, if strong { ROW_LINE_STRONG } else { ROW_LINE }),
            );
            key -= 1;
        }

        // 垂直网格线：细分线 / 拍线 / 小节线。
        let visible_beats = (zones.grid.width() / view.ppb) as f64;
        let end_beat = view.left_beat + visible_beats;
        let mut step = if self.snap > 0.0 { self.snap } else { 0.25 };
        while step * (view.ppb as f64) < 7.0 {
            step *= 2.0;
        }
        let mut beat = (view.left_beat / step).floor() * step;
        if beat < 0.0 {
            beat = 0.0;
        }
        let mut guard = 0;
        while beat <= end_beat + step && guard < 5000 {
            let x = view.x_of(beat);
            let rounded = beat.round();
            let is_beat = (beat - rounded).abs() < 1e-6;
            let is_bar = is_beat && (rounded as i64).rem_euclid(4) == 0;
            let (width, color) = if is_bar {
                (1.2, BAR_LINE)
            } else if is_beat {
                (1.0, BEAT_LINE)
            } else {
                (1.0, SUB_LINE)
            };
            painter.line_segment(
                [
                    Pos2::new(x, zones.grid.top()),
                    Pos2::new(x, zones.grid.bottom()),
                ],
                Stroke::new(width, color),
            );
            beat += step;
            guard += 1;
        }

        // 幽灵音符：其他场景的参考，置于真实音符之下且不可交互。
        if self.show_ghosts {
            for ghost in ghosts {
                let rect = Rect::from_min_size(
                    Pos2::new(view.x_of(ghost.start), view.row_top(ghost.key as i32)),
                    Vec2::new(
                        (ghost.length as f32 * view.ppb).max(3.0),
                        (view.key_height - 1.0).max(2.0),
                    ),
                );
                if rect.right() < zones.grid.left() || rect.left() > zones.grid.right() {
                    continue;
                }
                painter.rect_filled(rect, 0.0, ghost_fill(ghost.color));
                painter.rect_stroke(
                    rect,
                    0.0,
                    Stroke::new(1.0, ghost_fill(ghost.color).gamma_multiply(1.4)),
                    StrokeKind::Inside,
                );
            }
        }

        painter.line_segment(
            [zones.grid.left_top(), zones.grid.left_bottom()],
            Stroke::new(1.0, Color32::from_rgb(0x10, 0x10, 0x14)),
        );
    }

    fn paint_notes(
        &self,
        ui: &egui::Ui,
        zones: &Zones,
        view: View,
        hovered_note: Option<usize>,
        hover_pos: Option<Pos2>,
    ) {
        let painter = ui.painter().with_clip_rect(zones.grid);
        let active = self.active_indices();
        let selected = selection_mask(self.notes.len(), &active);

        for (index, note) in self.notes.iter().enumerate() {
            let rect = view.note_rect(note);
            if rect.right() < zones.grid.left() - 4.0 || rect.left() > zones.grid.right() + 4.0 {
                continue;
            }
            if rect.bottom() < zones.grid.top() || rect.top() > zones.grid.bottom() {
                continue;
            }

            let active = note.channel == self.selected_channel;
            let color = note_color(
                channel_color(note.channel),
                note.velocity,
                active,
                hovered_note == Some(index),
            );
            painter.rect_filled(rect, 0.0, color);
            let is_selected = selected.get(index).copied().unwrap_or(false);
            if is_selected {
                painter.rect_stroke(
                    rect,
                    0.0,
                    Stroke::new(1.5, Color32::WHITE),
                    StrokeKind::Inside,
                );
            } else {
                painter.rect_stroke(rect, 0.0, Stroke::new(1.0, NOTE_BORDER), StrokeKind::Inside);
            }

            if rect.width() > 26.0 && view.key_height >= 10.0 {
                painter.text(
                    rect.left_center() + Vec2::new(4.0, 0.0),
                    Align2::LEFT_CENTER,
                    note_name(note.key),
                    FontId::proportional(9.0),
                    Color32::from_black_alpha(140),
                );
            }
        }

        if let (Some(index), Some(pos)) = (hovered_note, hover_pos) {
            if let Some(note) = self.notes.get(index) {
                let rect = view.note_rect(note);
                if pos.x >= rect.right() - NOTE_EDGE_SLOP {
                    painter.rect_filled(
                        Rect::from_min_max(
                            Pos2::new(rect.right() - 3.0, rect.top() + 2.0),
                            Pos2::new(rect.right() - 1.0, rect.bottom() - 2.0),
                        ),
                        1.0,
                        Color32::from_white_alpha(190),
                    );
                }
            }
        }
    }

    fn paint_playhead(&self, ui: &egui::Ui, zones: &Zones, view: View, playhead_beats: f64) {
        if !playhead_beats.is_finite() {
            return;
        }
        let x = view.x_of(playhead_beats);
        if x < zones.grid.left() || x > zones.grid.right() {
            return;
        }
        let painter = ui.painter().with_clip_rect(zones.grid);
        painter.line_segment(
            [
                Pos2::new(x, zones.grid.top()),
                Pos2::new(x, zones.grid.bottom()),
            ],
            Stroke::new(1.5, PLAYHEAD_COLOR),
        );
    }

    fn paint_keys(
        &self,
        ui: &egui::Ui,
        zones: &Zones,
        view: View,
        hover_pos: Option<Pos2>,
        now: f64,
    ) {
        let painter = ui.painter().with_clip_rect(zones.keys);
        painter.rect_filled(zones.keys, 0.0, PANEL_BG);

        let hover_key = if ui.rect_contains_pointer(zones.keys) {
            hover_pos.map(|pos| view.key_at(pos.y).clamp(0, 127))
        } else {
            None
        };

        let low_key = view.key_at(zones.keys.bottom()).clamp(0, 127);
        let high_key = view.key_at(zones.keys.top()).clamp(0, 127);
        let mut key = high_key;
        while key >= low_key {
            let top = view.row_top(key);
            let row = Rect::from_min_size(
                Pos2::new(zones.keys.left(), top),
                Vec2::new(zones.keys.width(), view.key_height),
            );
            let black = is_black_key(key as u8);
            let hovered = hover_key == Some(key);
            let held = self.held_key == Some(key as u8);
            let flashing = self
                .key_flash
                .is_some_and(|(flash_key, until)| flash_key == key as u8 && now < until);
            let mut white_fill = if hovered {
                WHITE_KEY.gamma_multiply(0.9)
            } else {
                WHITE_KEY
            };
            if held {
                white_fill = if black {
                    self.color.gamma_multiply(0.6)
                } else {
                    self.color
                };
            } else if flashing {
                white_fill = self.color.gamma_multiply(1.05);
            }
            painter.rect_filled(row, 0.0, white_fill);
            if black {
                let mut black_fill = if hovered {
                    BLACK_KEY.gamma_multiply(1.6)
                } else {
                    BLACK_KEY
                };
                if held {
                    black_fill = self.color;
                } else if flashing {
                    black_fill = self.color.gamma_multiply(0.8);
                }
                let key_rect = Rect::from_min_size(
                    row.left_top(),
                    Vec2::new(row.width() * 0.62, row.height()),
                );
                painter.rect_filled(key_rect, 0.0, black_fill);
                painter.line_segment(
                    [key_rect.right_top(), key_rect.right_bottom()],
                    Stroke::new(1.0, Color32::from_rgb(0x10, 0x10, 0x14)),
                );
            }
            painter.line_segment(
                [row.left_bottom(), row.right_bottom()],
                Stroke::new(1.0, Color32::from_rgb(0x7c, 0x7c, 0x84)),
            );
            if self.last_key == key as u8 {
                painter.rect_filled(
                    Rect::from_min_max(
                        Pos2::new(row.right() - 3.0, row.top() + 1.0),
                        Pos2::new(row.right(), row.bottom() - 1.0),
                    ),
                    0.0,
                    self.color.gamma_multiply(0.9),
                );
            }
            if key.rem_euclid(12) == 0 {
                painter.text(
                    row.left_center() + Vec2::new(5.0, 0.0),
                    Align2::LEFT_CENTER,
                    format!("C{}", key / 12 - 1),
                    FontId::proportional(10.0),
                    if black {
                        BLACK_KEY_TEXT
                    } else {
                        WHITE_KEY_TEXT
                    },
                );
            }
            key -= 1;
        }

        painter.line_segment(
            [zones.keys.right_top(), zones.keys.right_bottom()],
            Stroke::new(1.5, Color32::from_rgb(0x10, 0x10, 0x14)),
        );
    }

    fn paint_splitter(&self, ui: &egui::Ui, zones: &Zones) {
        let painter = ui.painter().with_clip_rect(zones.area);
        let hovered = self.show_velocity && ui.rect_contains_pointer(zones.splitter);
        painter.rect_filled(
            zones.splitter,
            0.0,
            if hovered { SPLITTER_HOVER } else { SPLITTER_BG },
        );
        painter.line_segment(
            [zones.splitter.left_top(), zones.splitter.right_top()],
            Stroke::new(1.0, Color32::from_rgb(0x14, 0x14, 0x18)),
        );
        let center = zones.splitter.center();
        painter.line_segment(
            [
                Pos2::new(center.x - 22.0, center.y),
                Pos2::new(center.x + 22.0, center.y),
            ],
            Stroke::new(
                2.0,
                if hovered {
                    Color32::from_gray(200)
                } else {
                    Color32::from_gray(110)
                },
            ),
        );
    }

    fn paint_velocity_lane(
        &self,
        ui: &egui::Ui,
        zones: &Zones,
        bars: &[(usize, Rect)],
        hovered_velocity: Option<usize>,
    ) {
        if !self.show_velocity {
            return;
        }
        let painter = ui.painter().with_clip_rect(zones.area);
        painter.rect_filled(zones.velocity_label, 0.0, PANEL_BG);
        painter.rect_filled(zones.velocity, 0.0, LANE_BG);
        painter.line_segment(
            [zones.velocity.left_top(), zones.velocity.right_top()],
            Stroke::new(1.0, Color32::from_rgb(0x10, 0x10, 0x14)),
        );
        painter.line_segment(
            [
                zones.velocity_label.right_top(),
                zones.velocity_label.right_bottom(),
            ],
            Stroke::new(1.0, Color32::from_rgb(0x10, 0x10, 0x14)),
        );

        let lane = ui.painter().with_clip_rect(zones.velocity);
        for guide in [1u8, 32, 64, 100, 127] {
            let y = velocity_y(zones.velocity, guide);
            lane.line_segment(
                [
                    Pos2::new(zones.velocity.left(), y),
                    Pos2::new(zones.velocity.right(), y),
                ],
                Stroke::new(
                    1.0,
                    if guide == 100 {
                        Color32::from_rgba_unmultiplied_const(255, 255, 255, 22)
                    } else {
                        Color32::from_rgba_unmultiplied_const(255, 255, 255, 9)
                    },
                ),
            );
        }

        let active = self.active_indices();
        let selected = selection_mask(self.notes.len(), &active);
        for (index, rect) in bars {
            let is_selected = selected.get(*index).copied().unwrap_or(false);
            let is_hovered = hovered_velocity == Some(*index);
            let mut color = channel_color(self.selected_channel).gamma_multiply(0.95);
            if is_hovered {
                color = color.gamma_multiply(1.25);
            }
            let line_color = if is_selected { Color32::WHITE } else { color };
            let center_x = rect.center().x;
            lane.line_segment(
                [
                    Pos2::new(center_x, rect.bottom()),
                    Pos2::new(center_x, rect.top()),
                ],
                Stroke::new(if is_selected { 1.4 } else { 1.0 }, line_color),
            );
            lane.circle_filled(Pos2::new(center_x, rect.top()), 2.6, line_color);
            if is_selected {
                lane.circle_stroke(
                    Pos2::new(center_x, rect.top()),
                    3.2,
                    Stroke::new(1.0, Color32::WHITE),
                );
            }
        }

        painter.text(
            zones.velocity_label.left_top() + Vec2::new(8.0, 6.0),
            Align2::LEFT_TOP,
            "Velocity",
            FontId::proportional(10.0),
            Color32::from_gray(150),
        );
        if let Some(index) = hovered_velocity {
            if let Some(note) = self.notes.get(index) {
                painter.text(
                    zones.velocity_label.left_top() + Vec2::new(8.0, 22.0),
                    Align2::LEFT_TOP,
                    format!("{}", note.velocity),
                    FontId::proportional(11.0),
                    Color32::from_gray(205),
                );
            }
        }
        if matches!(self.gesture, Some(Gesture::Velocity { .. })) {
            if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
                let value = velocity_from_y(zones.velocity, pos.y);
                painter.text(
                    Pos2::new(pos.x + 8.0, pos.y - 14.0),
                    Align2::LEFT_TOP,
                    format!("力度 {value}"),
                    FontId::proportional(11.0),
                    Color32::WHITE,
                );
            }
        }
    }

    fn paint_overlays(
        &self,
        ui: &egui::Ui,
        zones: &Zones,
        view: View,
        hover_pos: Option<Pos2>,
        hovered_note: Option<usize>,
    ) {
        let painter = ui.painter().with_clip_rect(zones.grid);

        // 绘制工具的落点预览。
        if self.tool == Tool::Draw && self.gesture.is_none() && hovered_note.is_none() {
            if let Some(pos) = hover_pos {
                if zones.grid.contains(pos) {
                    let start =
                        self.snapped_press_beat(view.beat_at(pos.x), ui.input(|i| i.modifiers.alt));
                    let length = self.default_note_length();
                    let key = view.key_at(pos.y).clamp(0, 127);
                    let rect = Rect::from_min_size(
                        Pos2::new(view.x_of(start), view.row_top(key)),
                        Vec2::new(
                            (length as f32 * view.ppb).max(4.0),
                            (view.key_height - 1.0).max(2.0),
                        ),
                    );
                    painter.rect_stroke(
                        rect,
                        0.0,
                        Stroke::new(
                            1.0,
                            channel_color(self.selected_channel).gamma_multiply(0.8),
                        ),
                        StrokeKind::Inside,
                    );
                }
            }
        }

        // 框选矩形。
        if let Some(Gesture::Marquee { origin, .. }) = &self.gesture {
            if let Some(pos) = hover_pos.or(ui.input(|i| i.pointer.interact_pos())) {
                let rect = Rect::from_two_pos(*origin, pos).intersect(zones.grid);
                painter.rect_filled(
                    rect,
                    0.0,
                    Color32::from_rgba_unmultiplied_const(160, 180, 220, 24),
                );
                painter.rect_stroke(
                    rect,
                    0.0,
                    Stroke::new(
                        1.0,
                        Color32::from_rgba_unmultiplied_const(200, 215, 245, 120),
                    ),
                    StrokeKind::Inside,
                );
            }
        }

        // 切开线：拖动时高亮；仅悬停时显示虚线预览。
        if self.tool == Tool::Slice {
            let cut = match &self.gesture {
                Some(Gesture::Slice { beat }) => Some((*beat, true)),
                _ => hover_pos
                    .filter(|pos| zones.grid.contains(*pos))
                    .map(|pos| {
                        (
                            self.snapped_cut_beat(
                                view.beat_at(pos.x),
                                ui.input(|i| i.modifiers.alt),
                            ),
                            false,
                        )
                    }),
            };
            if let Some((beat, active)) = cut {
                let x = view.x_of(beat);
                if x >= zones.grid.left() && x <= zones.grid.right() {
                    painter.line_segment(
                        [
                            Pos2::new(x, zones.grid.top()),
                            Pos2::new(x, zones.grid.bottom()),
                        ],
                        Stroke::new(
                            if active { 1.5 } else { 1.0 },
                            if active {
                                Color32::from_rgb(255, 210, 120)
                            } else {
                                Color32::from_rgba_unmultiplied_const(255, 255, 255, 80)
                            },
                        ),
                    );
                }
            }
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

fn snap_floor(value: f64, step: f64) -> f64 {
    if step <= 0.0 || !step.is_finite() {
        value.max(0.0)
    } else {
        ((value / step).floor() * step).max(0.0)
    }
}

fn snap_ceil(value: f64, step: f64) -> f64 {
    if step <= 0.0 || !step.is_finite() {
        value.max(0.0)
    } else {
        ((value / step).ceil() * step).max(0.0)
    }
}

fn snap_round(value: f64, step: f64) -> f64 {
    if step <= 0.0 || !step.is_finite() {
        value.max(0.0)
    } else {
        ((value / step).round() * step).max(0.0)
    }
}

/// 吸附一个“位移量”，允许负值（向左移动/缩短）。
fn snap_delta_round(value: f64, step: f64) -> f64 {
    if step <= 0.0 || !step.is_finite() {
        value
    } else {
        (value / step).round() * step
    }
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

fn selection_mask(len: usize, selection: &[usize]) -> Vec<bool> {
    let mut mask = vec![false; len];
    for index in selection {
        if let Some(slot) = mask.get_mut(*index) {
            *slot = true;
        }
    }
    mask
}

// ---- 纯函数：切开/合并/量化/等分 ------------------------------------------

fn slice_note(note: &MidiNote, cut: f64) -> Option<(MidiNote, MidiNote)> {
    if !cut.is_finite() || cut <= note.start || cut >= note.end() {
        return None;
    }
    let left = cut - note.start;
    let right = note.end() - cut;
    if left < SLIVER || right < SLIVER {
        return None;
    }
    Some((
        MidiNote {
            channel: note.channel,
            key: note.key,
            velocity: note.velocity,
            start: note.start,
            length: left,
        },
        MidiNote {
            channel: note.channel,
            key: note.key,
            velocity: note.velocity,
            start: cut,
            length: right,
        },
    ))
}

fn slice_notes(notes: &mut Vec<MidiNote>, cut: f64) -> bool {
    let mut changed = false;
    let mut rebuilt = Vec::with_capacity(notes.len() + 2);
    for note in notes.iter() {
        match slice_note(note, cut) {
            Some((left, right)) => {
                rebuilt.push(left);
                rebuilt.push(right);
                changed = true;
            }
            None => rebuilt.push(note.clone()),
        }
    }
    if changed {
        *notes = rebuilt;
    }
    changed
}

fn glue_notes(notes: &mut Vec<MidiNote>, selection: &[usize]) -> bool {
    let selected = selection_mask(notes.len(), selection);
    let mut groups: BTreeMap<(u8, u8), Vec<usize>> = BTreeMap::new();
    for (index, note) in notes.iter().enumerate() {
        if selected.get(index).copied().unwrap_or(false) {
            groups
                .entry((note.channel, note.key))
                .or_default()
                .push(index);
        }
    }

    let mut runs: Vec<((u8, u8), Vec<usize>)> = Vec::new();
    for (key, mut indices) in groups {
        indices.sort_by(|a, b| {
            let Some(note_a) = notes.get(*a) else {
                return std::cmp::Ordering::Equal;
            };
            let Some(note_b) = notes.get(*b) else {
                return std::cmp::Ordering::Equal;
            };
            note_a
                .start
                .total_cmp(&note_b.start)
                .then(note_a.end().total_cmp(&note_b.end()))
        });
        let mut run: Vec<usize> = Vec::new();
        let mut run_end = 0.0;
        for index in indices {
            let Some(note) = notes.get(index) else {
                continue;
            };
            if run.is_empty() {
                run_end = note.end();
                run.push(index);
            } else if note.start <= run_end + 1e-6 {
                run_end = run_end.max(note.end());
                run.push(index);
            } else {
                if run.len() > 1 {
                    runs.push((key, std::mem::take(&mut run)));
                } else {
                    run.clear();
                }
                run_end = note.end();
                run.push(index);
            }
        }
        if run.len() > 1 {
            runs.push((key, run));
        }
    }

    if runs.is_empty() {
        return false;
    }

    let mut remove = vec![false; notes.len()];
    let mut merged = Vec::new();
    for (key, indices) in &runs {
        let Some(first) = indices.first().and_then(|index| notes.get(*index)) else {
            continue;
        };
        let velocity = first.velocity;
        let channel = first.channel;
        let mut start = f64::INFINITY;
        let mut end = f64::NEG_INFINITY;
        for index in indices {
            if let Some(note) = notes.get(*index) {
                start = start.min(note.start);
                end = end.max(note.end());
                if let Some(slot) = remove.get_mut(*index) {
                    *slot = true;
                }
            }
        }
        if start.is_finite() && end.is_finite() && end > start {
            merged.push(MidiNote {
                channel,
                key: key.1,
                velocity,
                start,
                length: (end - start).max(SLIVER),
            });
        }
    }

    let mut rebuilt = Vec::with_capacity(notes.len());
    for (index, note) in notes.iter().enumerate() {
        if !remove.get(index).copied().unwrap_or(false) {
            rebuilt.push(note.clone());
        }
    }
    rebuilt.extend(merged);
    *notes = rebuilt;
    true
}

fn quantize_notes(notes: &mut [MidiNote], selection: &[usize], step: f64) -> bool {
    if step <= 0.0 || !step.is_finite() {
        return false;
    }
    let mask = selection_mask(notes.len(), selection);
    let mut changed = false;
    for (index, note) in notes.iter_mut().enumerate() {
        if !mask.get(index).copied().unwrap_or(false) {
            continue;
        }
        let start = snap_round(note.start, step);
        let mut end = snap_round(note.end(), step);
        if end <= start {
            end = start + step;
        }
        if (start - note.start).abs() > 1e-9 || (end - note.end()).abs() > 1e-9 {
            note.start = start;
            note.length = end - start;
            changed = true;
        }
    }
    changed
}

fn chop_notes(notes: &mut Vec<MidiNote>, selection: &[usize], step: f64) -> bool {
    if step <= 0.0 || !step.is_finite() {
        return false;
    }
    let mask = if selection.is_empty() {
        vec![true; notes.len()]
    } else {
        selection_mask(notes.len(), selection)
    };

    let mut rebuilt = Vec::with_capacity(notes.len() + 4);
    let mut changed = false;
    for (index, note) in notes.iter().enumerate() {
        if !mask.get(index).copied().unwrap_or(false) {
            rebuilt.push(note.clone());
            continue;
        }
        let mut cuts = Vec::new();
        let mut start = note.start;
        let first = (note.start / step).floor() as i64 + 1;
        let mut k = first;
        let mut guard = 0;
        loop {
            let cut = k as f64 * step;
            if cut >= note.end() - 1e-9 || guard > 4096 {
                break;
            }
            if cut > note.start + 1e-9 && cut - start >= SLIVER && note.end() - cut >= SLIVER {
                cuts.push(cut);
                start = cut;
            }
            k += 1;
            guard += 1;
        }
        if cuts.is_empty() {
            rebuilt.push(note.clone());
            continue;
        }
        changed = true;
        let mut segment_start = note.start;
        for cut in cuts {
            rebuilt.push(MidiNote {
                channel: note.channel,
                key: note.key,
                velocity: note.velocity,
                start: segment_start,
                length: cut - segment_start,
            });
            segment_start = cut;
        }
        rebuilt.push(MidiNote {
            channel: note.channel,
            key: note.key,
            velocity: note.velocity,
            start: segment_start,
            length: note.end() - segment_start,
        });
    }

    if changed {
        *notes = rebuilt;
    }
    changed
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
    CHANNEL_PALETTE[midi_channel as usize % CHANNEL_PALETTE.len()]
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

// ---- 测试 ------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn note(key: u8, start: f64) -> MidiNote {
        MidiNote {
            channel: 0,
            key,
            velocity: 100,
            start,
            length: 1.0,
        }
    }

    fn snap(notes: Vec<MidiNote>) -> Snapshot {
        Snapshot { notes, ppq: 480 }
    }

    fn test_view() -> View {
        View {
            grid: Rect::from_min_size(Pos2::new(64.0, 22.0), Vec2::new(800.0, 500.0)),
            left_beat: 0.0,
            ppb: 70.0,
            key_height: KEY_HEIGHT,
            scroll_y: 0.0,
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
        assert_eq!(history.redo(a), Some(b.clone()));
        assert_eq!(history.redo(b), None);
    }

    #[test]
    fn history_caps_at_100() {
        let mut history = History::new();
        for i in 0..101 {
            history.record(snap(vec![note(60, i as f64)]));
        }
        assert_eq!(history.undo.len(), HISTORY_LIMIT);
        assert_eq!(
            history.undo.first().map(|(_, snapshot)| snapshot),
            Some(&snap(vec![note(60, 1.0)]))
        );
        assert_eq!(
            history.undo.last().map(|(_, snapshot)| snapshot),
            Some(&snap(vec![note(60, 100.0)]))
        );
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

    #[test]
    fn editor_history_stamps_monotonic_seq() {
        let mut history = History::new();
        history.record(snap(vec![note(60, 0.0)]));
        history.record(snap(vec![note(61, 0.0)]));

        let first = history.undo[0].0;
        let second = history.undo[1].0;
        assert!(first >= 1, "首个序号必须 >= 1，实际 {first}");
        assert!(second > first, "第二个序号必须更大：{first} -> {second}");
    }

    #[test]
    fn editor_history_record_marks_clock_editor_write() {
        let mut editor = editor_with(vec![note(60, 0.0)]);
        let clock = Rc::new(HistoryClock::new());
        editor.set_clock(clock.clone());

        editor.history.record(editor.snapshot());

        assert!(clock.take_editor_write(), "记录后应标记编辑器写入");
    }

    #[test]
    fn editor_history_undo_reuses_entry_seq() {
        let mut history = History::new();
        let a = snap(vec![note(60, 0.0)]);
        let b = snap(vec![note(60, 0.0), note(64, 1.0)]);
        history.record(a);

        let before = history.top_undo_seq();
        assert!(before.is_some(), "撤销栈顶应有序号");
        let _ = history.undo(b);
        assert_eq!(history.top_redo_seq(), before);
    }

    #[test]
    fn editor_history_redo_reuses_entry_seq() {
        let mut history = History::new();
        let a = snap(vec![note(60, 0.0)]);
        let b = snap(vec![note(60, 0.0), note(64, 1.0)]);
        history.record(a);

        let _ = history.undo(b.clone());
        let before = history.top_redo_seq();
        assert!(before.is_some(), "重做栈顶应有序号");
        let _ = history.redo(b);
        assert_eq!(history.top_undo_seq(), before);
    }

    #[test]
    fn end_gesture_without_changes_records_no_step() {
        let mut editor = editor_with(vec![note(60, 0.0)]);
        editor.gesture_snapshot = Some(editor.snapshot());
        editor.gesture_dirty = true;

        assert!(!editor.end_gesture());
        assert!(editor.history.undo.is_empty());
    }

    fn editor_with(notes: Vec<MidiNote>) -> EditorState {
        EditorState::new(0, "Pattern".to_owned(), Color32::RED, notes, 120.0, 480)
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

        editor.retarget(2, "Other Pattern".to_owned(), Color32::BLUE);
        assert_eq!(editor.pattern_id, 2);
        assert_eq!(editor.name, "Other Pattern");
        assert_eq!(editor.color, Color32::BLUE);
        assert!(editor.selected.is_none());
        assert_eq!(editor.history.undo.len(), 1);

        let current = editor.snapshot();
        let restored = editor.history.undo(current).unwrap();
        editor.restore_snapshot(restored);
        assert_eq!(editor.notes, a);
    }

    #[test]
    fn undo_does_not_restore_bpm() {
        let mut editor = editor_with(vec![note(60, 0.0)]);
        editor.history.record(editor.snapshot());

        editor.notes = vec![note(64, 2.0)];
        editor.bpm = 90.0;
        editor.ppq = 960;
        let current = editor.snapshot();
        let restored = editor.history.undo(current).unwrap();
        editor.restore_snapshot(restored);

        assert_eq!(editor.notes, vec![note(60, 0.0)]);
        assert_eq!(editor.bpm, 90.0);
        assert_eq!(editor.ppq, 480);
    }

    #[test]
    fn external_file_bpm_is_ignored() {
        let notes = vec![note(60, 0.0)];
        let mut editor = editor_with(notes.clone());

        assert!(!editor.apply_external_notes(notes.clone(), 90.0, 480));
        assert_eq!(editor.bpm, 120.0);
        assert!(editor.history.undo.is_empty());

        assert!(editor.apply_external_notes(notes.clone(), 90.0, 960));
        assert_eq!(editor.bpm, 120.0);
        assert_eq!(editor.ppq, 960);
        assert_eq!(editor.history.undo.len(), 1);

        let current = editor.snapshot();
        let restored = editor.history.undo(current).unwrap();
        editor.restore_snapshot(restored);
        assert_eq!(editor.ppq, 480);
        assert_eq!(editor.bpm, 120.0);
    }

    fn erase_pointer(pos: Pos2, down: bool, released: bool) -> PointerFrame {
        PointerFrame {
            primary_pressed: false,
            primary_released: false,
            primary_down: false,
            secondary_pressed: false,
            secondary_down: down,
            secondary_released: released,
            middle_pressed: false,
            middle_released: false,
            middle_down: false,
            press_pos: Some(pos),
            hover_pos: Some(pos),
            interact_pos: Some(pos),
            modifiers: Modifiers::NONE,
            time: 1.0,
        }
    }

    fn ch_note(channel: u8, key: u8, start: f64) -> MidiNote {
        MidiNote {
            channel,
            key,
            velocity: 100,
            start,
            length: 1.0,
        }
    }

    fn press_erase(editor: &mut EditorState, view: View, pos: Pos2) {
        editor.begin_gesture(Gesture::Erase);
        if editor.erase_at(view, pos) {
            editor.gesture_dirty = true;
        } else {
            editor.clear_selection();
        }
    }

    #[test]
    fn stacked_note_right_click_erases_all_in_one_undo() {
        let mut editor = editor_with(vec![
            note(60, 0.0),
            MidiNote {
                channel: 0,
                key: 60,
                velocity: 90,
                start: 0.0,
                length: 1.0,
            },
            note(64, 1.0),
        ]);
        let view = test_view();
        let pos = Pos2::new(view.x_of(0.25), view.row_top(60) + 2.0);

        press_erase(&mut editor, view, pos);
        assert_eq!(editor.notes, vec![note(64, 1.0)]);
        assert!(editor.history.undo.is_empty());
        assert!(editor.end_gesture());
        assert_eq!(editor.history.undo.len(), 1);

        let current = editor.snapshot();
        let restored = editor.history.undo(current).unwrap();
        editor.restore_snapshot(restored);
        assert_eq!(editor.notes.len(), 3);
    }

    #[test]
    fn right_click_empty_space_clears_selection_without_undo() {
        let mut editor = editor_with(vec![note(60, 0.0)]);
        editor.set_selection(vec![0]);
        let view = test_view();
        let pos = Pos2::new(view.x_of(4.0), view.row_top(60) + 2.0);

        press_erase(&mut editor, view, pos);
        assert!(!editor.end_gesture());
        assert!(editor.selection.is_empty());
        assert!(editor.history.undo.is_empty());
        assert_eq!(editor.notes.len(), 1);
    }

    #[test]
    fn held_erase_across_frames_is_one_undo() {
        let mut editor = editor_with(vec![note(100, 0.0), note(102, 1.0), note(104, 2.0)]);
        let view = test_view();
        let p1 = Pos2::new(view.x_of(0.25), view.row_top(100) + 2.0);
        let p2 = Pos2::new(view.x_of(1.25), view.row_top(102) + 2.0);

        press_erase(&mut editor, view, p1);
        assert_eq!(editor.notes.len(), 2);
        assert!(editor.history.undo.is_empty());

        let gesture = editor.gesture.take().expect("erase gesture");
        let (next, changed) = editor.step_gesture(
            gesture,
            &erase_pointer(p2, true, false),
            view,
            Rect::NOTHING,
            Rect::NOTHING,
        );
        assert!(!changed);
        editor.gesture = next;
        assert_eq!(editor.notes.len(), 1);
        assert_eq!(editor.notes[0].key, 104);
        assert!(editor.history.undo.is_empty());

        let gesture = editor.gesture.take().expect("erase gesture");
        let (next, changed) = editor.step_gesture(
            gesture,
            &erase_pointer(p2, false, true),
            view,
            Rect::NOTHING,
            Rect::NOTHING,
        );
        assert!(next.is_none());
        assert!(changed);
        assert_eq!(editor.history.undo.len(), 1);

        let current = editor.snapshot();
        let restored = editor.history.undo(current).unwrap();
        editor.restore_snapshot(restored);
        assert_eq!(editor.notes.len(), 3);
    }

    #[test]
    fn erase_ignores_inactive_channel() {
        let mut editor = editor_with(vec![ch_note(0, 60, 0.0), ch_note(9, 60, 0.0)]);
        editor.selected_channel = 0;
        let view = test_view();
        let pos = Pos2::new(view.x_of(0.25), view.row_top(60) + 2.0);

        press_erase(&mut editor, view, pos);
        assert!(editor.end_gesture());
        assert_eq!(editor.notes.len(), 1);
        assert_eq!(editor.notes[0].channel, 9);
    }

    #[test]
    fn delete_and_move_ignore_inactive_channel() {
        let mut editor = editor_with(vec![ch_note(0, 60, 0.0), ch_note(9, 62, 1.0)]);
        editor.selected_channel = 0;
        editor.set_selection(vec![0, 1]);
        assert!(editor.delete_selection());
        assert_eq!(editor.notes.len(), 1);
        assert_eq!(editor.notes[0].channel, 9);

        let mut editor = editor_with(vec![ch_note(0, 60, 0.0), ch_note(9, 60, 0.0)]);
        editor.selected_channel = 0;
        editor.set_selection(vec![0, 1]);
        let view = test_view();
        editor.begin_move(Pos2::new(view.x_of(0.25), view.row_top(60) + 2.0));
        let gesture = editor.gesture.take().expect("move gesture");
        let moved = Pos2::new(view.x_of(0.25), view.row_top(62) + 2.0);
        let mut pointer = preview_pointer(1.0, moved);
        pointer.primary_pressed = false;
        let _ = editor.step_gesture(gesture, &pointer, view, Rect::NOTHING, Rect::NOTHING);
        assert_eq!(editor.notes[0].channel, 0);
        assert_eq!(editor.notes[0].key, 62);
        assert_eq!(editor.notes[1].channel, 9);
        assert_eq!(editor.notes[1].key, 60);
    }

    #[test]
    fn creation_stamps_selected_channel() {
        let mut editor = editor_with(Vec::new());
        editor.selected_channel = 3;
        let view = test_view();
        let pos = Pos2::new(view.x_of(0.25), view.row_top(60) + 2.0);

        editor.press_grid(view, pos, &preview_pointer(1.0, pos));
        assert_eq!(editor.notes.len(), 1);
        assert_eq!(editor.notes[0].channel, 3);
    }

    #[test]
    fn velocity_bars_only_include_active_channel() {
        let notes = vec![ch_note(0, 60, 0.0), ch_note(9, 60, 0.0)];
        let view = test_view();
        let lane = Rect::from_min_size(Pos2::new(64.0, 400.0), Vec2::new(800.0, 80.0));

        let bars = velocity_bar_rects(&notes, view, lane, 0);
        assert_eq!(bars.len(), 1);
        assert_eq!(bars[0].0, 0);
    }

    #[test]
    fn channel_palette_is_deterministic_and_dims_inactive() {
        assert_eq!(channel_color(0), channel_color(0));
        assert_ne!(channel_color(0), channel_color(9));
        assert_eq!(channel_color(16), channel_color(0));

        let base = channel_color(0);
        let total = |color: Color32| color.r() as u32 + color.g() as u32 + color.b() as u32;
        let active = note_color(base, 100, true, false);
        let inactive = note_color(base, 100, false, false);
        let hovered = note_color(base, 100, true, true);
        assert!(total(inactive) < total(active));
        assert!(total(hovered) > total(active));
    }

    #[test]
    fn articulation_change_reports_action() {
        let mut editor = editor_with(Vec::new());
        editor.set_channels(vec![EditorChannel {
            midi_channel: 2,
            name: "Lead".to_owned(),
            articulation: Articulation::Sustain,
        }]);
        editor.selected_channel = 2;

        assert_eq!(editor.active_channel().map(|channel| channel.name.as_str()), Some("Lead"));
        assert_eq!(
            editor.apply_articulation_change(Articulation::Staccato),
            Some((2, Articulation::Staccato))
        );
        assert_eq!(editor.channels[0].articulation, Articulation::Staccato);
        assert_eq!(editor.apply_articulation_change(Articulation::Staccato), None);

        let action = EditorAction::default();
        assert!(action.articulation.is_none());
    }

    fn preview_pointer(time: f64, pos: Pos2) -> PointerFrame {
        PointerFrame {
            primary_pressed: true,
            primary_released: false,
            primary_down: true,
            secondary_pressed: false,
            secondary_down: false,
            secondary_released: false,
            middle_pressed: false,
            middle_released: false,
            middle_down: false,
            press_pos: Some(pos),
            hover_pos: Some(pos),
            interact_pos: Some(pos),
            modifiers: Modifiers::NONE,
            time,
        }
    }

    #[test]
    fn preview_emit_is_rate_limited() {
        let mut editor = editor_with(Vec::new());

        editor.emit_preview(60, 100, 1.0);
        assert_eq!(
            editor.preview_queue,
            vec![PreviewNote {
                key: 60,
                velocity: 100,
                sustained: false
            }]
        );

        editor.emit_preview(60, 100, 1.01);
        assert_eq!(editor.preview_queue.len(), 1);

        editor.emit_preview(60, 100, 1.2);
        assert_eq!(editor.preview_queue.len(), 2);
    }

    #[test]
    fn key_press_holds_sustained_preview() {
        let mut editor = editor_with(Vec::new());
        let view = test_view();
        let pos = Pos2::new(view.x_of(0.0), view.row_top(60) + 2.0);

        editor.press_key(view, pos, 1.0);

        assert_eq!(editor.held_key, Some(60));
        assert_eq!(
            editor.preview_queue,
            vec![PreviewNote {
                key: 60,
                velocity: 100,
                sustained: true
            }]
        );
    }

    #[test]
    fn key_release_emits_note_off() {
        let mut editor = editor_with(Vec::new());
        let view = test_view();
        let pos = Pos2::new(view.x_of(0.0), view.row_top(60) + 2.0);

        editor.press_key(view, pos, 1.0);
        editor.preview_off_queue.clear();

        assert!(editor.release_held_key());
        assert_eq!(editor.held_key, None);
        assert_eq!(editor.preview_off_queue, vec![60]);
        assert!(!editor.release_held_key());
        assert_eq!(editor.preview_off_queue, vec![60]);
    }

    #[test]
    fn pressing_another_key_releases_previous() {
        let mut editor = editor_with(Vec::new());
        let view = test_view();
        let pos60 = Pos2::new(view.x_of(0.0), view.row_top(60) + 2.0);
        let pos62 = Pos2::new(view.x_of(0.0), view.row_top(62) + 2.0);

        editor.press_key(view, pos60, 1.0);
        editor.preview_queue.clear();
        editor.preview_off_queue.clear();

        editor.press_key(view, pos62, 1.1);

        assert_eq!(editor.preview_off_queue, vec![60]);
        assert_eq!(editor.held_key, Some(62));
        assert_eq!(
            editor.preview_queue.last(),
            Some(&PreviewNote {
                key: 62,
                velocity: 100,
                sustained: true
            })
        );
    }

    #[test]
    fn held_key_should_release_on_up_or_focus_loss() {
        assert!(held_key_should_release(true, false, true));
        assert!(held_key_should_release(true, true, false));
        assert!(!held_key_should_release(true, true, true));
        assert!(!held_key_should_release(false, false, true));
    }

    #[test]
    fn preview_emits_on_note_creation() {
        let mut editor = editor_with(Vec::new());
        let view = test_view();
        let pos = Pos2::new(view.x_of(0.25), view.row_top(60) + 2.0);

        editor.press_grid(view, pos, &preview_pointer(1.0, pos));
        assert_eq!(editor.notes.len(), 1);
        assert_eq!(
            editor.preview_queue,
            vec![PreviewNote {
                key: 60,
                velocity: 100,
                sustained: false
            }]
        );
    }

    #[test]
    fn preview_emits_on_move_pitch_change() {
        let mut editor = editor_with(vec![note(60, 0.0)]);
        editor.set_selection(vec![0]);
        let view = test_view();
        editor.begin_move(Pos2::new(view.x_of(0.25), view.row_top(60) + 2.0));
        let gesture = editor.gesture.take().expect("move gesture");

        let pos = Pos2::new(view.x_of(0.25), view.row_top(62) + 2.0);
        let mut pointer = preview_pointer(1.0, pos);
        pointer.primary_pressed = false;
        let (next, _) = editor.step_gesture(gesture, &pointer, view, Rect::NOTHING, Rect::NOTHING);

        assert!(next.is_some());
        assert_eq!(editor.notes[0].key, 62);
        assert!(editor
            .preview_queue
            .iter()
            .any(|preview| preview.key == 62));
    }

    #[test]
    fn preview_not_emitted_on_resize() {
        let mut editor = editor_with(vec![note(60, 0.0)]);
        editor.set_selection(vec![0]);
        let view = test_view();
        editor.begin_resize(Pos2::new(view.x_of(0.9), view.row_top(60) + 2.0));
        let gesture = editor.gesture.take().expect("resize gesture");

        let pos = Pos2::new(view.x_of(1.5), view.row_top(60) + 2.0);
        let mut pointer = preview_pointer(1.0, pos);
        pointer.primary_pressed = false;
        editor.step_gesture(gesture, &pointer, view, Rect::NOTHING, Rect::NOTHING);

        assert!(editor.preview_queue.is_empty());
    }

    #[test]
    fn ruler_seek_beat_clamps_negative() {
        let view = test_view();
        assert_eq!(ruler_seek_beat(view, view.grid.left() + 140.0), 2.0);
        assert_eq!(ruler_seek_beat(view, view.grid.left() - 500.0), 0.0);
    }

    #[test]
    fn scrollbar_thumb_round_trips_beat() {
        let track = Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(720.0, 8.0));
        let visible = 8.0;
        let total = 40.0;
        for left in [0.0, 5.0, 16.0, 32.0] {
            let thumb = scrollbar_thumb_rect(track, left, visible, total);
            let beat = scrollbar_beat_at_x(track, thumb.center().x, visible, total);
            assert!((beat - left).abs() < 1e-6, "left={left} got {beat}");
        }
    }

    #[test]
    fn scrollbar_thumb_clamps() {
        let track = Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(720.0, 8.0));
        let visible = 8.0;
        let total = 40.0;

        let thumb = scrollbar_thumb_rect(track, 999.0, visible, total);
        assert!((thumb.right() - track.right()).abs() < 1e-4);

        let beat = scrollbar_beat_at_x(track, track.right() + 100.0, visible, total);
        assert!((beat - (total - visible)).abs() < 1e-6);

        let drag = scrollbar_beat_from_drag(track, 10.0, -9999.0, visible, total);
        assert_eq!(drag, 0.0);
        let drag = scrollbar_beat_from_drag(track, 10.0, 9999.0, visible, total);
        assert!((drag - (total - visible)).abs() < 1e-6);

        let full = scrollbar_thumb_rect(track, 0.0, 40.0, 8.0);
        assert!((full.width() - track.width()).abs() < 1e-4);
        assert_eq!(scrollbar_beat_at_x(track, track.center().x, 40.0, 8.0), 0.0);
    }

    #[test]
    fn vertical_drag_maps_to_pitch() {
        assert_eq!(key_from_vertical_drag(60, -KEY_HEIGHT * 2.0), 62);
        assert_eq!(key_from_vertical_drag(60, KEY_HEIGHT * 3.0), 57);
        assert_eq!(key_from_vertical_drag(60, KEY_HEIGHT * 0.4), 60);
        assert_eq!(key_from_vertical_drag(60, KEY_HEIGHT * 0.6), 59);
        assert_eq!(key_from_vertical_drag(1, KEY_HEIGHT * 5.0), 0);
        assert_eq!(key_from_vertical_drag(126, -KEY_HEIGHT * 10.0), 127);
    }

    #[test]
    fn snap_helpers_floor_ceil_round() {
        assert_eq!(snap_floor(0.3, 0.25), 0.25);
        assert_eq!(snap_ceil(0.3, 0.25), 0.5);
        assert_eq!(snap_round(0.3, 0.25), 0.25);
        assert_eq!(snap_round(0.4, 0.25), 0.5);
        assert_eq!(snap_floor(0.3, 0.0), 0.3);
        assert_eq!(snap_ceil(0.3, 0.0), 0.3);
        assert_eq!(snap_round(-0.2, 0.25), 0.0);
        assert_eq!(snap_delta_round(-0.3, 0.25), -0.25);
        assert_eq!(snap_delta_round(-0.4, 0.25), -0.5);
        assert_eq!(snap_delta_round(0.3, 0.0), 0.3);
        assert_eq!(snap_label(0.0), "无");
        assert_eq!(snap_label(0.125), "1/32");
        assert_eq!(snap_label(4.0), "1 小节");
    }

    #[test]
    fn slice_note_preserves_velocity_and_drops_slivers() {
        let original = MidiNote {
            channel: 0,
            key: 60,
            velocity: 77,
            start: 1.0,
            length: 2.0,
        };
        let (left, right) = slice_note(&original, 2.0).unwrap();
        assert_eq!(left.start, 1.0);
        assert_eq!(left.length, 1.0);
        assert_eq!(right.start, 2.0);
        assert_eq!(right.length, 1.0);
        assert_eq!(left.velocity, 77);
        assert_eq!(right.velocity, 77);
        assert_eq!(left.key, 60);
        assert_eq!(right.key, 60);

        assert!(slice_note(&original, 1.0).is_none());
        assert!(slice_note(&original, 3.0).is_none());
        assert!(slice_note(&original, 1.0 + SLIVER * 0.5).is_none());
    }

    #[test]
    fn slice_notes_splits_all_spanning_notes() {
        let mut notes = vec![
            MidiNote {
                channel: 0,
                key: 60,
                velocity: 100,
                start: 0.0,
                length: 2.0,
            },
            MidiNote {
                channel: 0,
                key: 64,
                velocity: 90,
                start: 2.0,
                length: 1.0,
            },
        ];
        assert!(slice_notes(&mut notes, 1.0));
        assert_eq!(notes.len(), 3);
        assert!(notes.iter().any(|note| note.key == 60
            && (note.start - 0.0).abs() < 1e-9
            && (note.length - 1.0).abs() < 1e-9));
        assert!(notes.iter().any(|note| note.key == 60
            && (note.start - 1.0).abs() < 1e-9
            && (note.length - 1.0).abs() < 1e-9));
        assert!(!slice_notes(&mut notes, 4.0));
    }

    #[test]
    fn glue_merges_touching_notes_on_same_key() {
        let mut notes = vec![
            MidiNote {
                channel: 0,
                key: 60,
                velocity: 100,
                start: 0.0,
                length: 1.0,
            },
            MidiNote {
                channel: 0,
                key: 60,
                velocity: 90,
                start: 1.0,
                length: 1.2,
            },
            MidiNote {
                channel: 0,
                key: 64,
                velocity: 80,
                start: 0.0,
                length: 1.0,
            },
        ];
        assert!(glue_notes(&mut notes, &[0, 1]));
        assert_eq!(notes.len(), 2);
        let merged = notes
            .iter()
            .find(|note| note.key == 60)
            .expect("merged note");
        assert!((merged.start - 0.0).abs() < 1e-9);
        assert!((merged.length - 2.2).abs() < 1e-9);
        assert!(notes.iter().any(|note| note.key == 64));
    }

    #[test]
    fn glue_does_not_merge_gaps() {
        let mut notes = vec![
            MidiNote {
                channel: 0,
                key: 60,
                velocity: 100,
                start: 0.0,
                length: 1.0,
            },
            MidiNote {
                channel: 0,
                key: 60,
                velocity: 100,
                start: 1.5,
                length: 1.0,
            },
        ];
        assert!(!glue_notes(&mut notes, &[0, 1]));
        assert_eq!(notes.len(), 2);
    }

    #[test]
    fn quantize_keeps_positive_length() {
        let mut notes = vec![MidiNote {
            channel: 0,
            key: 60,
            velocity: 100,
            start: 0.1,
            length: 0.1,
        }];
        assert!(quantize_notes(&mut notes, &[0], 0.25));
        assert!((notes[0].start - 0.0).abs() < 1e-9);
        assert!(notes[0].length > 0.0);
        assert!((notes[0].length - 0.25).abs() < 1e-9);
    }

    #[test]
    fn chop_splits_selected_note_at_grid_lines() {
        let mut notes = vec![MidiNote {
            channel: 0,
            key: 60,
            velocity: 100,
            start: 0.0,
            length: 2.0,
        }];
        assert!(chop_notes(&mut notes, &[], 0.5));
        assert_eq!(notes.len(), 4);
        for (index, note) in notes.iter().enumerate() {
            assert!((note.start - index as f64 * 0.5).abs() < 1e-9);
            assert!((note.length - 0.5).abs() < 1e-9);
        }
    }

    #[test]
    fn key_y_roundtrip() {
        let view = test_view();
        for key in [0i32, 1, 60, 127] {
            let y = view.row_top(key) + view.key_height * 0.5;
            assert_eq!(view.key_at(y), key);
        }
    }

    #[test]
    fn hit_test_prefers_topmost_note() {
        let view = test_view();
        let notes = vec![
            MidiNote {
                channel: 0,
                key: 60,
                velocity: 100,
                start: 0.0,
                length: 1.0,
            },
            MidiNote {
                channel: 0,
                key: 60,
                velocity: 90,
                start: 0.0,
                length: 1.0,
            },
        ];
        let pos = Pos2::new(view.x_of(0.25), view.row_top(60) + 2.0);
        assert_eq!(hit_test_note(&notes, view, pos, 0), Some(1));
        assert_eq!(hit_test_note(&notes, view, pos, 9), None);
        let empty = Pos2::new(view.x_of(3.0), view.row_top(60) + 2.0);
        assert_eq!(hit_test_note(&notes, view, empty, 0), None);
    }

    #[test]
    fn note_edge_hit_zone_is_on_the_right() {
        let view = test_view();
        let notes = vec![note(60, 0.0)];
        let rect = view.note_rect(&notes[0]);
        let right = Pos2::new(rect.right() - 2.0, rect.center().y);
        let middle = Pos2::new(rect.center().x - NOTE_EDGE_SLOP, rect.center().y);
        assert_eq!(note_edge_at(&notes, view, right, 0), Some(0));
        assert_eq!(note_edge_at(&notes, view, middle, 0), None);
    }

    #[test]
    fn velocity_maps_full_range() {
        let lane = Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(100.0, 100.0));
        assert_eq!(velocity_from_y(lane, lane.top()), 127);
        assert_eq!(velocity_from_y(lane, lane.bottom()), 1);
        assert_eq!(velocity_y(lane, 127), lane.top() + 4.0);
        assert!((velocity_y(lane, 1) - (lane.bottom() - 3.0)).abs() < 1.0);
    }

    #[test]
    fn velocity_hit_uses_full_column_height() {
        let lane = Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(100.0, 100.0));
        let bars = vec![(
            0,
            Rect::from_min_max(Pos2::new(20.0, 60.0), Pos2::new(26.0, lane.bottom() - 3.0)),
        )];
        assert_eq!(velocity_hit(&bars, Pos2::new(23.0, 10.0)), Some(0));
        assert_eq!(velocity_hit(&bars, Pos2::new(23.0, 90.0)), Some(0));
        assert_eq!(velocity_hit(&bars, Pos2::new(60.0, 50.0)), None);
    }

    #[test]
    fn selection_mirror_tracks_last_index() {
        let mut editor = editor_with(vec![note(60, 0.0), note(62, 1.0)]);
        editor.set_selection(vec![0, 1]);
        assert_eq!(editor.selected, Some(1));
        editor.toggle_selection(1);
        assert_eq!(editor.selected, Some(0));
        editor.toggle_selection(0);
        assert_eq!(editor.selected, None);
    }
}
