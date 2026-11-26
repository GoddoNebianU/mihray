//! 时间线（轨道行、场景块、缩略音符）的纯几何辅助函数。
//!
//! 这些函数不接触 egui 上下文或应用状态，方便单元测试；界面两侧（左侧轨道
//! 名称栏与右侧场景泳道）都从 [`row_rect`] / [`row_top`] 取行位置，保证对齐。
//!
//! The playlist UI now uses `ui::playlist_geometry`; these helpers are kept
//! (with their tests) as reference geometry and for future thumbnail work.
#![allow(dead_code)]

use eframe::egui::{Pos2, Rect, Vec2};
use mihray::midi::MidiNote;
use mihray::project::DEFAULT_BPM;

/// 场景块在行内的上下留白（与旧版 `row.top() + 5.0` 一致）。
pub const SCENE_INSET: f32 = 5.0;
/// 场景块的最小宽度，空 MIDI 也能被点击/拖动。
pub const MIN_SCENE_WIDTH: f32 = 10.0;
/// 低于该宽度的场景块不画缩略音符，避免糊成一团。
pub const MIN_THUMBNAIL_WIDTH: f32 = 24.0;
/// 单个场景块最多绘制的缩略音符数量。
pub const THUMBNAIL_MAX_NOTES: usize = 160;
/// 缩略音符区域顶部给场景名预留的高度。
pub const THUMBNAIL_TOP_INSET: f32 = 16.0;
/// 单个缩略音符的绘制高度。
pub const THUMBNAIL_NOTE_HEIGHT: f32 = 2.5;
/// 缩略图至少覆盖的半音范围；少于该范围时围绕中心展开，避免单音糊成一条线。
pub const MIN_THUMBNAIL_RANGE: i32 = 8;

/// 第 `index` 行的顶边相对行区域原点（标尺顶部）的偏移。
///
/// 行之间严格无缝隙：`row_top(h, r, i) + r == row_top(h, r, i + 1)`。
pub fn row_top(ruler_height: f32, row_height: f32, index: usize) -> f32 {
    ruler_height + row_height * index as f32
}

/// 以 `origin`（标尺左上角）为原点的第 `index` 行矩形。
///
/// 左侧 gutter 与右侧泳道传入各自的 `origin` 和宽度，但 `ruler_height` /
/// `row_height` / `index` 相同，因此两侧行高与行顶完全一致。
pub fn row_rect(
    origin: Pos2,
    ruler_height: f32,
    row_height: f32,
    width: f32,
    index: usize,
) -> Rect {
    Rect::from_min_size(
        Pos2::new(
            origin.x,
            origin.y + row_top(ruler_height, row_height, index),
        ),
        Vec2::new(width.max(0.0), row_height.max(0.0)),
    )
}

/// 场景时长（秒）：音符拍数按工程 BPM 换算，文件 tempo 不参与。
pub fn scene_seconds(duration_beats: f64, bpm: f64) -> f32 {
    let bpm = if bpm.is_finite() && bpm > 0.0 {
        bpm
    } else {
        DEFAULT_BPM
    };
    if !duration_beats.is_finite() {
        return 0.0;
    }
    let seconds = duration_beats.max(0.0) * 60.0 / bpm;
    if seconds.is_finite() {
        seconds as f32
    } else {
        0.0
    }
}

/// 场景块矩形：按时间线秒偏移，宽度由工程 BPM 下的场景时长决定。
pub fn scene_rect(
    row: Rect,
    start_seconds: f32,
    duration_seconds: f32,
    pixels_per_second: f32,
) -> Rect {
    let pps = if pixels_per_second.is_finite() && pixels_per_second > 0.0 {
        pixels_per_second
    } else {
        1.0
    };
    let start = if start_seconds.is_finite() {
        start_seconds.max(0.0)
    } else {
        0.0
    };
    let duration = if duration_seconds.is_finite() {
        duration_seconds.max(0.0)
    } else {
        0.0
    };
    let height = (row.height() - SCENE_INSET * 2.0).max(1.0);
    Rect::from_min_size(
        Pos2::new(row.left() + start * pps, row.top() + SCENE_INSET),
        Vec2::new((duration * pps).max(MIN_SCENE_WIDTH), height),
    )
}

/// 生成场景块内的缩略音符矩形。
///
/// * `notes` 的 `start`/`length` 是相对场景的拍，按 `duration_beats` 映射到
///   场景块宽度（因此与工程 BPM 下的块宽一致）。
/// * `visible` 是当前视口裁剪矩形；不可见或过窄的场景直接返回空。
/// * 超过 `max_notes` 时按等距抽样，避免大场景每帧绘制上千个小矩形。
/// * 返回的矩形都已裁剪到场景块内部。
pub fn thumbnail_note_rects(
    scene: Rect,
    visible: Rect,
    notes: &[MidiNote],
    duration_beats: f64,
    bpm: f64,
    max_notes: usize,
) -> Vec<Rect> {
    if notes.is_empty()
        || max_notes == 0
        || !scene.is_positive()
        || !visible.is_positive()
        || !scene.intersects(visible)
        || scene.width() < MIN_THUMBNAIL_WIDTH
        || !duration_beats.is_finite()
        || duration_beats <= 0.0
    {
        return Vec::new();
    }
    let scene_seconds = scene_seconds(duration_beats, bpm);
    if scene_seconds <= f32::EPSILON {
        return Vec::new();
    }
    let seconds_per_beat = scene_seconds / duration_beats as f32;
    let strip = Rect::from_min_max(
        Pos2::new(scene.left() + 2.0, scene.top() + THUMBNAIL_TOP_INSET),
        Pos2::new(scene.right() - 2.0, scene.bottom() - 2.0),
    );
    if strip.width() <= 0.5 || strip.height() <= 0.5 {
        return Vec::new();
    }
    // 用场景自身的音高范围而不是整个 0..127，短音域也能分辨出不同音高。
    let (low_key, high_key) = pitch_window(notes);
    let pitch_span = (high_key - low_key).max(1) as f32;
    let stride = notes.len().div_ceil(max_notes).max(1);
    let mut rects = Vec::with_capacity(max_notes.min(notes.len()));
    for note in notes.iter().step_by(stride) {
        let note_start = note.start.max(0.0) as f32;
        let note_end = (note.start.max(0.0) + note.length.max(0.0)) as f32;
        let x0 = scene.left() + note_start * seconds_per_beat / scene_seconds * scene.width();
        let x1 = scene.left() + note_end * seconds_per_beat / scene_seconds * scene.width();
        if x1 < scene.left() || x0 > scene.right() {
            continue;
        }
        let x0 = x0.max(strip.left());
        let mut x1 = x1.max(x0 + 1.0).min(strip.right());
        // 相邻整拍音符在缩略图里留出 1px 缝隙，避免连成一条实线。
        if x1 - x0 > 2.0 {
            x1 -= 0.75;
        }
        let height = THUMBNAIL_NOTE_HEIGHT.min(strip.height());
        let pitch = (i32::from(note.key.min(127)) - low_key).clamp(0, high_key - low_key) as f32;
        let y = strip.bottom() - height - pitch / pitch_span * (strip.height() - height).max(0.0);
        let rect = Rect::from_min_max(Pos2::new(x0, y), Pos2::new(x1, y + height));
        let clipped = rect.intersect(strip).intersect(visible);
        if clipped.is_positive() {
            rects.push(clipped);
            if rects.len() >= max_notes {
                break;
            }
        }
    }
    rects
}

/// 场景缩略图的音高窗口：至少 `MIN_THUMBNAIL_RANGE` 个半音，并夹在 0..=127。
fn pitch_window(notes: &[MidiNote]) -> (i32, i32) {
    let mut low = 127i32;
    let mut high = 0i32;
    for note in notes {
        let key = i32::from(note.key.min(127));
        low = low.min(key);
        high = high.max(key);
    }
    if low > high {
        return (60, 67);
    }
    let span = high - low;
    if span >= MIN_THUMBNAIL_RANGE {
        return (low, high);
    }
    let center = (low + high) / 2;
    let mut window_low = center - MIN_THUMBNAIL_RANGE / 2;
    let mut window_high = window_low + MIN_THUMBNAIL_RANGE;
    if window_low < 0 {
        window_high -= window_low;
        window_low = 0;
    }
    if window_high > 127 {
        window_low -= window_high - 127;
        window_high = 127;
    }
    (window_low.max(0), window_high.min(127))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(key: u8, start: f64, length: f64) -> MidiNote {
        MidiNote {
            channel: 0,
            key,
            velocity: 100,
            start,
            length,
        }
    }

    #[test]
    fn rows_are_contiguous_from_ruler_bottom() {
        let origin = Pos2::new(10.0, 20.0);
        let ruler = 28.0;
        let row = 44.0;
        let first = row_rect(origin, ruler, row, 300.0, 0);
        let second = row_rect(origin, ruler, row, 300.0, 1);
        let third = row_rect(origin, ruler, row, 300.0, 2);

        assert!((first.top() - (origin.y + ruler)).abs() < 1e-4);
        assert!((first.bottom() - second.top()).abs() < 1e-4);
        assert!((second.bottom() - third.top()).abs() < 1e-4);
        assert!((third.top() - (origin.y + ruler + 2.0 * row)).abs() < 1e-4);
        assert_eq!(first.height(), row);
        assert_eq!(first.width(), 300.0);
        assert!((row_top(ruler, row, 3) - (ruler + 3.0 * row)).abs() < 1e-4);
    }

    #[test]
    fn gutter_and_lane_rows_share_vertical_geometry() {
        let ruler = 28.0;
        let row = 44.0;
        let gutter = row_rect(Pos2::new(0.0, 100.0), ruler, row, 150.0, 5);
        let lane = row_rect(Pos2::new(150.0, 100.0), ruler, row, 900.0, 5);
        assert!((gutter.top() - lane.top()).abs() < 1e-4);
        assert!((gutter.bottom() - lane.bottom()).abs() < 1e-4);
        assert_eq!(gutter.left(), 0.0);
        assert_eq!(lane.left(), 150.0);
    }

    #[test]
    fn scene_seconds_follow_project_bpm() {
        assert!((scene_seconds(4.0, 120.0) - 2.0).abs() < 1e-5);
        assert!((scene_seconds(4.0, 60.0) - 4.0).abs() < 1e-5);
        assert!((scene_seconds(2.0, 90.0) - 2.0 * 60.0 / 90.0).abs() < 1e-5);
        assert_eq!(scene_seconds(4.0, 0.0), 2.0);
        assert_eq!(scene_seconds(f64::NAN, 120.0), 0.0);
        assert_eq!(scene_seconds(-4.0, 120.0), 0.0);
    }

    #[test]
    fn scene_rect_applies_start_and_min_width() {
        let row = Rect::from_min_size(Pos2::new(20.0, 50.0), Vec2::new(800.0, 44.0));
        let placed = scene_rect(row, 2.0, 1.0, 10.0);
        assert!((placed.left() - 40.0).abs() < 1e-4);
        assert!((placed.top() - 55.0).abs() < 1e-4);
        assert!((placed.width() - 10.0).abs() < 1e-4);
        assert!((placed.height() - 34.0).abs() < 1e-4);

        let tiny = scene_rect(row, 0.0, 0.0, 60.0);
        assert_eq!(tiny.width(), MIN_SCENE_WIDTH);
    }

    #[test]
    fn empty_notes_draw_no_thumbnails() {
        let scene = Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(200.0, 34.0));
        assert!(thumbnail_note_rects(scene, scene, &[], 4.0, 120.0, 100).is_empty());
    }

    #[test]
    fn thumbnail_rects_stay_inside_scene() {
        let scene = Rect::from_min_size(Pos2::new(100.0, 10.0), Vec2::new(200.0, 34.0));
        let notes = [
            note(0, -2.0, 1.0),
            note(60, 1.0, 0.5),
            note(127, 3.0, 8.0),
            note(64, 4.0, 0.25),
        ];
        let rects = thumbnail_note_rects(scene, scene, &notes, 4.0, 120.0, 100);
        assert!(!rects.is_empty());
        for rect in &rects {
            assert!(rect.min.x >= scene.left() - 1e-3);
            assert!(rect.max.x <= scene.right() + 1e-3);
            assert!(rect.min.y >= scene.top() - 1e-3);
            assert!(rect.max.y <= scene.bottom() + 1e-3);
            assert!(rect.width() > 0.0);
            assert!(rect.height() > 0.0);
        }
    }

    #[test]
    fn thumbnail_note_pitch_maps_from_bottom_to_top() {
        let scene = Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(200.0, 34.0));
        let low = thumbnail_note_rects(scene, scene, &[note(0, 0.0, 1.0)], 4.0, 120.0, 10);
        let high = thumbnail_note_rects(scene, scene, &[note(127, 0.0, 1.0)], 4.0, 120.0, 10);
        assert!((low[0].bottom() - (scene.bottom() - 2.0)).abs() < 1e-3);
        assert!((high[0].top() - (scene.top() + THUMBNAIL_TOP_INSET)).abs() < 1e-3);
        assert!(high[0].top() < low[0].top());
    }

    #[test]
    fn thumbnails_are_capped_and_sampled() {
        let scene = Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(400.0, 34.0));
        let notes: Vec<MidiNote> = (0..1000)
            .map(|index| note((index % 128) as u8, index as f64 * 0.01, 0.01))
            .collect();
        let rects = thumbnail_note_rects(scene, scene, &notes, 16.0, 120.0, 64);
        assert!(rects.len() <= 64);
        assert!(
            rects.len() >= 60,
            "sampling dropped too many notes: {}",
            rects.len()
        );
    }

    #[test]
    fn thumbnails_skip_invisible_or_narrow_scenes() {
        let scene = Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(200.0, 34.0));
        let elsewhere = Rect::from_min_size(Pos2::new(500.0, 0.0), Vec2::new(100.0, 100.0));
        let notes = [note(60, 1.0, 1.0)];
        assert!(thumbnail_note_rects(scene, elsewhere, &notes, 4.0, 120.0, 32).is_empty());

        let narrow = Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(10.0, 34.0));
        assert!(thumbnail_note_rects(narrow, narrow, &notes, 4.0, 120.0, 32).is_empty());
    }

    #[test]
    fn thumbnail_distinct_pitches_use_distinct_rows() {
        let scene = Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(300.0, 34.0));
        let notes = [note(60, 0.0, 1.0), note(64, 1.0, 1.0), note(67, 2.0, 1.0)];
        let rects = thumbnail_note_rects(scene, scene, &notes, 4.0, 120.0, 10);
        assert_eq!(rects.len(), 3);
        assert!(rects[0].top() > rects[1].top());
        assert!(rects[1].top() > rects[2].top());
    }

    #[test]
    fn thumbnail_adjacent_notes_leave_a_gap() {
        let scene = Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(300.0, 34.0));
        let notes = [note(60, 0.0, 1.0), note(60, 1.0, 1.0)];
        let rects = thumbnail_note_rects(scene, scene, &notes, 2.0, 120.0, 10);
        assert_eq!(rects.len(), 2);
        assert!(
            rects[0].right() < rects[1].left(),
            "adjacent thumbnails must not touch: {:?} {:?}",
            rects[0],
            rects[1]
        );
    }

    #[test]
    fn thumbnails_require_positive_duration() {
        let scene = Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(200.0, 34.0));
        let notes = [note(60, 0.0, 1.0)];
        assert!(thumbnail_note_rects(scene, scene, &notes, 0.0, 120.0, 32).is_empty());
    }
}
