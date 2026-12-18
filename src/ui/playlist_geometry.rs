use eframe::egui::{Pos2, Rect, Vec2};
use mihray::arrangement::clip_window;
use mihray::midi::MidiNote;
use mihray::project::Clip;

pub const MIN_PPB: f32 = 8.0;
pub const MAX_PPB: f32 = 400.0;
pub const DEFAULT_PPB: f32 = 32.0;
pub const MIN_CLIP_BEATS: f64 = 0.25;
pub const SCROLLBAR_MIN_THUMB: f32 = 24.0;
pub const SNAP_BEATS: f64 = 0.25;
pub const ROW_H: f32 = 52.0;
pub const MIN_PATTERN_BEATS: f64 = 8.0;

pub fn x_of(beat: f64, lane_left: f32, left_beat: f64, ppb: f32) -> f32 {
    lane_left + ((beat - left_beat) as f32) * ppb.max(1e-3)
}

pub fn beat_at(x: f32, lane_left: f32, left_beat: f64, ppb: f32) -> f64 {
    left_beat + f64::from(x - lane_left) / f64::from(ppb.max(1e-3))
}

pub fn zoom_left(left_beat: f64, old_ppb: f32, new_ppb: f32, anchor_x: f32, lane_left: f32) -> f64 {
    let anchor_beat = beat_at(anchor_x, lane_left, left_beat, old_ppb);
    let new_left = anchor_beat - f64::from(anchor_x - lane_left) / f64::from(new_ppb.max(1e-3));
    new_left.max(0.0)
}

pub fn snap_beat(value: f64) -> f64 {
    (value / SNAP_BEATS).round() * SNAP_BEATS
}

pub fn effective_len(clip: &Clip, pattern_len: f64) -> f64 {
    clip_window(clip, pattern_len)
        .map(|(offset, end)| (end - offset).max(MIN_CLIP_BEATS))
        .unwrap_or(MIN_CLIP_BEATS)
}

pub fn clip_rect(
    start: f64,
    len: f64,
    lane_left: f32,
    row_top: f32,
    left_beat: f64,
    ppb: f32,
    height: f32,
) -> Rect {
    let x = x_of(start, lane_left, left_beat, ppb);
    let width = ((len.max(0.0) as f32) * ppb).min(f32::MAX);
    Rect::from_min_size(
        Pos2::new(x, row_top),
        Vec2::new(width, height.max(1.0)),
    )
}

pub fn row_index_at(y: f32, body_top: f32, scroll_y: f32, row_height: f32) -> Option<usize> {
    if row_height <= 0.0 || y < body_top {
        return None;
    }
    let row = ((y - body_top + scroll_y) / row_height).floor();
    (row >= 0.0).then_some(row as usize)
}

pub fn scrollbar_metrics(track: Rect, visible: f64, total: f64) -> (f32, f64) {
    let track_width = track.width().max(1.0);
    let visible = visible.max(0.0);
    let total = total.max(visible);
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

pub fn scrollbar_thumb_rect(track: Rect, left_beat: f64, visible: f64, total: f64) -> Rect {
    let (thumb_width, max_left) = scrollbar_metrics(track, visible, total);
    let travel = (track.width() - thumb_width).max(0.0);
    let t = if max_left > 0.0 {
        (left_beat / max_left).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let x = track.left() + travel * t;
    Rect::from_min_max(
        Pos2::new(x, track.top()),
        Pos2::new(x + thumb_width, track.bottom().max(track.top() + 1.0)),
    )
}

pub fn scrollbar_beat_at_x(track: Rect, x: f32, visible: f64, total: f64) -> f64 {
    let (thumb_width, max_left) = scrollbar_metrics(track, visible, total);
    if max_left <= 0.0 {
        return 0.0;
    }
    let travel = (track.width() - thumb_width).max(0.0);
    if travel <= 1e-3 {
        return 0.0;
    }
    let t = ((x - track.left() - thumb_width * 0.5) / travel).clamp(0.0, 1.0);
    f64::from(t) * max_left
}

pub fn scrollbar_beat_from_drag(
    track: Rect,
    start_left: f64,
    dx: f32,
    visible: f64,
    total: f64,
) -> f64 {
    let (thumb_width, max_left) = scrollbar_metrics(track, visible, total);
    if max_left <= 0.0 {
        return 0.0;
    }
    let travel = (track.width() - thumb_width).max(0.0);
    if travel <= 1e-3 {
        return start_left.clamp(0.0, max_left);
    }
    (start_left + f64::from(dx / travel) * max_left).clamp(0.0, max_left)
}

pub const MIN_THUMBNAIL_WIDTH: f32 = 24.0;
pub const THUMBNAIL_MAX_NOTES: usize = 160;
const THUMBNAIL_TOP_INSET: f32 = 17.0;
const THUMBNAIL_BOTTOM_INSET: f32 = 3.0;
const THUMBNAIL_SIDE_INSET: f32 = 2.0;
const THUMBNAIL_NOTE_HEIGHT: f32 = 2.5;
const MIN_THUMBNAIL_RANGE: i32 = 8;

pub fn clip_thumbnail_rects(
    clip: Rect,
    visible: Rect,
    notes: &[MidiNote],
    offset: f64,
    length: f64,
    max_notes: usize,
) -> Vec<Rect> {
    if notes.is_empty()
        || max_notes == 0
        || !length.is_finite()
        || length <= 0.0
        || !clip.is_positive()
        || !visible.is_positive()
        || !clip.intersects(visible)
        || clip.width() < MIN_THUMBNAIL_WIDTH
    {
        return Vec::new();
    }
    let strip = Rect::from_min_max(
        Pos2::new(clip.left() + THUMBNAIL_SIDE_INSET, clip.top() + THUMBNAIL_TOP_INSET),
        Pos2::new(
            clip.right() - THUMBNAIL_SIDE_INSET,
            clip.bottom() - THUMBNAIL_BOTTOM_INSET,
        ),
    );
    if strip.width() <= 0.5 || strip.height() <= 0.5 {
        return Vec::new();
    }

    let mut low = 127i32;
    let mut high = 0i32;
    let mut in_window = 0usize;
    for note in notes {
        let start = note.start - offset;
        if start + note.length <= 0.0 || start >= length {
            continue;
        }
        let key = i32::from(note.key.min(127));
        low = low.min(key);
        high = high.max(key);
        in_window += 1;
    }
    if in_window == 0 {
        return Vec::new();
    }
    let (low, high) = pitch_window(low, high);
    let pitch_span = (high - low).max(1) as f32;
    let stride = in_window.div_ceil(max_notes).max(1);
    let mut rects = Vec::with_capacity(max_notes.min(in_window));

    let mut seen = 0usize;
    for note in notes {
        let start = note.start - offset;
        let end = start + note.length.max(0.0);
        if end <= 0.0 || start >= length {
            continue;
        }
        let index = seen;
        seen += 1;
        if !index.is_multiple_of(stride) {
            continue;
        }
        let x0 = strip.left() + ((start.max(0.0) / length) as f32) * strip.width();
        let mut x1 = strip.left() + ((end.min(length) / length) as f32) * strip.width();
        let x0 = x0.max(strip.left());
        if x1 - x0 > 2.0 {
            x1 -= 0.75;
        }
        let x1 = x1.max(x0 + 1.0).min(strip.right());
        let height = THUMBNAIL_NOTE_HEIGHT.min(strip.height());
        let pitch = (i32::from(note.key.min(127)) - low).clamp(0, high - low) as f32;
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

fn pitch_window(low: i32, high: i32) -> (i32, i32) {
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

    fn clip(start: f64, offset: f64, length: Option<f64>) -> Clip {
        Clip {
            pattern: 0,
            start,
            length,
            offset,
            muted: false,
        }
    }

    #[test]
    fn beat_round_trips_through_x() {
        let lane_left = 120.0;
        for beat in [0.0, 0.25, 3.5, 16.0, 99.75] {
            let x = x_of(beat, lane_left, 4.0, 37.0);
            let back = beat_at(x, lane_left, 4.0, 37.0);
            assert!((back - beat).abs() < 1e-9, "beat {beat} -> {back}");
        }
    }

    #[test]
    fn zoom_keeps_anchor_beat_fixed() {
        let lane_left = 100.0;
        let anchor_x = 340.0;
        let left = 8.0;
        let old_ppb = 24.0;
        let anchor_beat = beat_at(anchor_x, lane_left, left, old_ppb);
        let new_left = zoom_left(left, old_ppb, 64.0, anchor_x, lane_left);
        let back = beat_at(anchor_x, lane_left, new_left, 64.0);
        assert!((back - anchor_beat).abs() < 1e-9);
    }

    #[test]
    fn zoom_clamps_left_to_zero() {
        assert_eq!(zoom_left(0.0, 10.0, 400.0, 200.0, 200.0), 0.0);
    }

    #[test]
    fn effective_length_falls_back_for_empty_pattern() {
        assert!((effective_len(&clip(0.0, 0.0, None), 4.0) - 4.0).abs() < 1e-9);
        assert!((effective_len(&clip(0.0, 1.0, None), 4.0) - 3.0).abs() < 1e-9);
        assert!((effective_len(&clip(0.0, 0.0, Some(2.0)), 4.0) - 2.0).abs() < 1e-9);
        assert!((effective_len(&clip(0.0, 0.0, Some(8.0)), 0.0) - 8.0).abs() < 1e-9);
        assert_eq!(effective_len(&clip(0.0, 0.0, None), 0.0), MIN_CLIP_BEATS);
        assert_eq!(effective_len(&clip(0.0, 9.0, None), 4.0), MIN_CLIP_BEATS);
    }

    #[test]
    fn clip_rect_never_returns_non_finite_width() {
        let rect = clip_rect(0.0, f64::MAX, 100.0, 50.0, 0.0, 32.0, 40.0);
        assert!(rect.width().is_finite(), "width {}", rect.width());
        assert!(rect.right().is_finite(), "right {}", rect.right());
    }

    #[test]
    fn clip_rect_tracks_zoom_and_scroll() {
        let rect = clip_rect(2.0, 4.0, 100.0, 50.0, 1.0, 10.0, 40.0);
        assert!((rect.left() - 110.0).abs() < 1e-4);
        assert!((rect.width() - 40.0).abs() < 1e-4);
        assert!((rect.top() - 50.0).abs() < 1e-4);
        let scrolled = clip_rect(2.0, 4.0, 100.0, 50.0, 3.0, 10.0, 40.0);
        assert!((scrolled.left() - 90.0).abs() < 1e-4);
    }

    #[test]
    fn scrollbar_thumb_round_trips_beat() {
        let track = Rect::from_min_size(Pos2::new(10.0, 0.0), Vec2::new(400.0, 14.0));
        for left in [0.0, 3.0, 12.0, 30.0] {
            let thumb = scrollbar_thumb_rect(track, left, 20.0, 60.0);
            let beat = scrollbar_beat_at_x(track, thumb.center().x, 20.0, 60.0);
            assert!((beat - left).abs() < 1e-4, "left {left} -> {beat}");
        }
    }

    #[test]
    fn scrollbar_clamps_and_handles_short_content() {
        let track = Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(300.0, 14.0));
        let thumb = scrollbar_thumb_rect(track, 999.0, 20.0, 60.0);
        assert!((thumb.right() - track.right()).abs() < 1e-4);
        let drag = scrollbar_beat_from_drag(track, 10.0, -9999.0, 20.0, 60.0);
        assert_eq!(drag, 0.0);
        let full = scrollbar_thumb_rect(track, 0.0, 40.0, 8.0);
        assert_eq!(full.width(), track.width());
        assert_eq!(scrollbar_beat_at_x(track, track.center().x, 40.0, 8.0), 0.0);
    }

    #[test]
    fn row_index_accounts_for_scroll() {
        assert_eq!(row_index_at(100.0, 100.0, 0.0, 50.0), Some(0));
        assert_eq!(row_index_at(149.0, 100.0, 0.0, 50.0), Some(0));
        assert_eq!(row_index_at(150.0, 100.0, 0.0, 50.0), Some(1));
        assert_eq!(row_index_at(100.0, 100.0, 50.0, 50.0), Some(1));
        assert_eq!(row_index_at(99.0, 100.0, 0.0, 50.0), None);
    }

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
    fn clip_thumbnails_are_empty_without_notes_or_width() {
        let clip = Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(200.0, 44.0));
        assert!(clip_thumbnail_rects(clip, clip, &[], 0.0, 4.0, 32).is_empty());
        let narrow = Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(10.0, 44.0));
        assert!(clip_thumbnail_rects(narrow, narrow, &[note(60, 0.0, 1.0)], 0.0, 4.0, 32).is_empty());
    }

    #[test]
    fn clip_thumbnails_stay_inside_clip_and_visible() {
        let clip = Rect::from_min_size(Pos2::new(100.0, 10.0), Vec2::new(200.0, 44.0));
        let visible = Rect::from_min_size(Pos2::new(150.0, 10.0), Vec2::new(100.0, 44.0));
        let notes = [note(60, 0.0, 1.0), note(67, 2.0, 2.0), note(72, 3.5, 4.0)];
        let rects = clip_thumbnail_rects(clip, visible, &notes, 0.0, 4.0, 32);
        assert!(!rects.is_empty());
        for rect in &rects {
            assert!(rect.min.x >= visible.left() - 1e-3);
            assert!(rect.max.x <= visible.right() + 1e-3);
            assert!(rect.min.y >= clip.top() - 1e-3);
            assert!(rect.max.y <= clip.bottom() + 1e-3);
            assert!(rect.is_positive());
        }
    }

    #[test]
    fn clip_thumbnails_respect_offset_window() {
        let clip = Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(200.0, 44.0));
        let notes = [note(60, 0.0, 1.0), note(64, 2.0, 1.0), note(67, 6.0, 1.0)];
        let rects = clip_thumbnail_rects(clip, clip, &notes, 2.0, 4.0, 32);
        assert_eq!(rects.len(), 1);
        assert!(rects[0].left() < clip.left() + 20.0);
    }

    #[test]
    fn clip_thumbnails_map_pitch_bottom_to_top() {
        let clip = Rect::from_min_size(Pos2::new(0.0, 0.0), Vec2::new(200.0, 44.0));
        let rects =
            clip_thumbnail_rects(clip, clip, &[note(48, 0.0, 1.0), note(72, 1.0, 1.0)], 0.0, 4.0, 8);
        assert_eq!(rects.len(), 2);
        assert!(rects[1].top() < rects[0].top());
    }
}
