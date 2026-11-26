use super::playlist_geometry::x_of;
use super::playlist_model::RowData;
use crate::ui::clip_color;
use crate::DawApp;
use eframe::egui::{self, pos2, vec2, Align2, Color32, FontId, Rect, Stroke};

pub const BG: Color32 = Color32::from_rgb(23, 25, 29);
const RULER_BG: Color32 = Color32::from_rgb(32, 35, 40);
const GUTTER_BG: Color32 = Color32::from_rgb(27, 29, 34);
const GRID_BAR: Color32 = Color32::from_rgb(55, 60, 68);
const GRID_BEAT: Color32 = Color32::from_rgb(42, 46, 53);
const PLAYHEAD: Color32 = Color32::from_rgb(240, 120, 90);

pub fn paint_ruler(painter: &egui::Painter, ruler: Rect, left: f64, ppb: f32, visible: f64) {
    let step = tick_step(ppb);
    let mut beat = (left / step).floor() * step;
    let clipped = painter.with_clip_rect(ruler);
    while beat <= left + visible + step {
        let x = x_of(beat, ruler.left(), left, ppb);
        if x >= ruler.left() && x <= ruler.right() + 1.0 {
            let bar = (beat % 4.0).abs() < 1e-6;
            let height = if bar { 10.0 } else { 5.0 };
            clipped.line_segment(
                [pos2(x, ruler.bottom() - height), pos2(x, ruler.bottom())],
                Stroke::new(1.0, Color32::from_gray(if bar { 150 } else { 90 })),
            );
            if bar && 4.0 * ppb >= 24.0 {
                let number = (beat / 4.0).round() as i64 + 1;
                clipped.text(
                    pos2(x + 3.0, ruler.top() + 3.0),
                    Align2::LEFT_TOP,
                    number.to_string(),
                    FontId::proportional(10.0),
                    Color32::from_gray(170),
                );
            }
        }
        beat += step;
    }
}

pub fn paint_grid(painter: &egui::Painter, lane: Rect, left: f64, ppb: f32, visible: f64) {
    let step = tick_step(ppb);
    let mut beat = (left / step).floor() * step;
    let clipped = painter.with_clip_rect(lane);
    while beat <= left + visible + step {
        let x = x_of(beat, lane.left(), left, ppb);
        if x >= lane.left() - 1.0 && x <= lane.right() + 1.0 {
            let bar = (beat % 4.0).abs() < 1e-6;
            clipped.line_segment(
                [pos2(x, lane.top()), pos2(x, lane.bottom())],
                Stroke::new(1.0, if bar { GRID_BAR } else { GRID_BEAT }),
            );
        }
        beat += step;
    }
}

pub fn paint_gutter_row(
    painter: &egui::Painter,
    app: &DawApp,
    row: &RowData,
    gutter_row: Rect,
    gutter: Rect,
) {
    let clipped = painter.with_clip_rect(gutter);
    if app.selected_track == Some(row.index) {
        clipped.rect_filled(
            gutter_row.intersect(gutter),
            0.0,
            Color32::from_rgb(48, 52, 62),
        );
    }
    let pattern_id = row.clips.first().map(|clip| clip.clip.pattern).unwrap_or(0);
    let color = clip_color(&app.project, row.linked_channel, pattern_id);
    clipped.rect_filled(
        Rect::from_min_max(
            gutter_row.min,
            pos2(gutter_row.left() + 4.0, gutter_row.bottom()),
        ),
        0.0,
        color,
    );
    let name_rect = Rect::from_min_max(
        pos2(gutter_row.left() + 8.0, gutter_row.top()),
        pos2(gutter_row.right() - 60.0, gutter_row.bottom()),
    );
    clipped.with_clip_rect(name_rect).text(
        pos2(gutter_row.left() + 12.0, gutter_row.top() + 8.0),
        Align2::LEFT_TOP,
        &row.name,
        FontId::proportional(12.5),
        Color32::from_gray(225),
    );
    let mute_rect = Rect::from_min_size(
        pos2(gutter_row.right() - 54.0, gutter_row.top() + 9.0),
        vec2(22.0, 18.0),
    );
    let solo_rect = Rect::from_min_size(
        pos2(gutter_row.right() - 28.0, gutter_row.top() + 9.0),
        vec2(22.0, 18.0),
    );
    paint_toggle(
        &clipped,
        mute_rect,
        "M",
        row.muted,
        Color32::from_rgb(200, 80, 80),
    );
    paint_toggle(
        &clipped,
        solo_rect,
        "S",
        row.solo,
        Color32::from_rgb(80, 170, 110),
    );
}

pub fn paint_row(painter: &egui::Painter, lane: Rect, row_index: usize, top: f32) {
    let row_rect = Rect::from_min_max(
        pos2(lane.left(), top),
        pos2(lane.right(), top + super::playlist_geometry::ROW_H),
    );
    let visible_rect = row_rect.intersect(lane);
    if visible_rect.width() <= 0.0 || visible_rect.height() <= 0.0 {
        return;
    }
    let fill = if row_index.is_multiple_of(2) {
        Color32::from_rgb(30, 33, 38)
    } else {
        Color32::from_rgb(27, 30, 35)
    };
    painter.rect_filled(visible_rect, 0.0, fill);
}

pub fn paint_playhead(
    painter: &egui::Painter,
    lane: Rect,
    ruler: Rect,
    beat: f64,
    left: f64,
    ppb: f32,
) {
    let x = x_of(beat, lane.left(), left, ppb);
    if x < lane.left() || x > lane.right() {
        return;
    }
    painter.line_segment(
        [pos2(x, ruler.top()), pos2(x, lane.bottom())],
        Stroke::new(1.5, PLAYHEAD),
    );
    painter.circle_filled(pos2(x, ruler.top() + 4.0), 3.0, PLAYHEAD);
}

fn paint_toggle(painter: &egui::Painter, rect: Rect, label: &str, on: bool, on_color: Color32) {
    painter.rect_filled(
        rect,
        0.0,
        if on { on_color } else { Color32::from_gray(48) },
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(10.0),
        Color32::WHITE,
    );
}

fn tick_step(ppb: f32) -> f64 {
    const STEPS: [f64; 11] = [
        0.25, 0.5, 1.0, 2.0, 4.0, 8.0, 16.0, 32.0, 64.0, 128.0, 256.0,
    ];
    for step in STEPS {
        if (step as f32) * ppb >= 28.0 {
            return step;
        }
    }
    256.0
}

pub fn ruler_background(painter: &egui::Painter, ruler: Rect) {
    painter.rect_filled(ruler, 0.0, RULER_BG);
}

pub fn gutter_background(painter: &egui::Painter, gutter: Rect) {
    painter.rect_filled(gutter, 0.0, GUTTER_BG);
}

#[cfg(test)]
mod tests {
    use super::tick_step;

    #[test]
    fn tick_step_keeps_ticks_readable() {
        assert_eq!(tick_step(8.0), 4.0);
        assert_eq!(tick_step(32.0), 1.0);
        assert_eq!(tick_step(400.0), 0.25);
    }
}
