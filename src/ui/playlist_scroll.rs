use super::playlist_geometry::{
    scrollbar_beat_at_x, scrollbar_beat_from_drag, scrollbar_thumb_rect, SCROLLBAR_MIN_THUMB,
};
use super::theme::color;
use eframe::egui::{self, pos2, vec2, CornerRadius, Id, Rect, Sense};

#[derive(Clone, Copy, Debug)]
pub struct ScrollDrag {
    start_value: f64,
    start_pos: f32,
}

#[derive(Default)]
pub struct ScrollState {
    drag: Option<ScrollDrag>,
    vdrag: Option<ScrollDrag>,
}

pub fn handle_hscroll(
    left_beat: &mut f64,
    state: &mut ScrollState,
    ui: &egui::Ui,
    track: Rect,
    visible: f64,
    total: f64,
) {
    let painter = ui.painter();
    painter.rect_filled(track, 0.0, color::SUNKEN);
    let thumb = scrollbar_thumb_rect(track, *left_beat, visible, total);
    let thumb_fill = if ui.rect_contains_pointer(track) {
        color::BORDER_STRONG
    } else {
        color::BORDER
    };
    painter.rect_filled(thumb, CornerRadius::same(2), thumb_fill);
    let response = ui.interact(track, Id::new("playlist-hscroll"), Sense::click_and_drag());
    if response.drag_started() {
        if let Some(pos) = response.interact_pointer_pos() {
            if !thumb.contains(pos) {
                *left_beat = scrollbar_beat_at_x(track, pos.x, visible, total);
            }
            state.drag = Some(ScrollDrag {
                start_value: *left_beat,
                start_pos: pos.x,
            });
        }
    } else if response.clicked() {
        if let Some(pos) = response.interact_pointer_pos() {
            *left_beat = scrollbar_beat_at_x(track, pos.x, visible, total);
        }
    }
    if let Some(drag) = state.drag {
        if response.dragged() {
            if let Some(pos) = response.interact_pointer_pos() {
                *left_beat = scrollbar_beat_from_drag(
                    track,
                    drag.start_value,
                    pos.x - drag.start_pos,
                    visible,
                    total,
                );
            }
        }
        if response.drag_stopped() || !ui.input(|input| input.pointer.primary_down()) {
            state.drag = None;
        }
    }
}

pub fn handle_vscroll(
    scroll_y: &mut f32,
    state: &mut ScrollState,
    ui: &egui::Ui,
    track: Rect,
    content_h: f32,
) {
    let painter = ui.painter();
    painter.rect_filled(track, 0.0, color::SUNKEN);
    let (thumb, max_scroll) = vertical_thumb(track, *scroll_y, content_h);
    let thumb_fill = if ui.rect_contains_pointer(track) {
        color::BORDER_STRONG
    } else {
        color::BORDER
    };
    painter.rect_filled(thumb, CornerRadius::same(2), thumb_fill);
    let response = ui.interact(track, Id::new("playlist-vscroll"), Sense::click_and_drag());
    if response.drag_started() {
        if let Some(pos) = response.interact_pointer_pos() {
            if !thumb.contains(pos) {
                *scroll_y = vertical_scroll_at(track, pos.y, content_h);
            }
            state.vdrag = Some(ScrollDrag {
                start_value: f64::from(*scroll_y),
                start_pos: pos.y,
            });
        }
    } else if response.clicked() {
        if let Some(pos) = response.interact_pointer_pos() {
            *scroll_y = vertical_scroll_at(track, pos.y, content_h);
        }
    }
    if let Some(drag) = state.vdrag {
        if response.dragged() {
            if let Some(pos) = response.interact_pointer_pos() {
                let travel = (track.height() - thumb.height()).max(1.0);
                *scroll_y = (drag.start_value as f32
                    + (pos.y - drag.start_pos) / travel * max_scroll)
                    .clamp(0.0, max_scroll);
            }
        }
        if response.drag_stopped() || !ui.input(|input| input.pointer.primary_down()) {
            state.vdrag = None;
        }
    }
}

fn vertical_thumb(track: Rect, scroll: f32, content_h: f32) -> (Rect, f32) {
    let view = track.height().max(1.0);
    let total = content_h.max(view);
    let max_scroll = (total - view).max(0.0);
    let thumb_h = if max_scroll <= 0.0 {
        view
    } else {
        (view * view / total)
            .max(SCROLLBAR_MIN_THUMB.min(view))
            .min(view)
    };
    let travel = (view - thumb_h).max(0.0);
    let t = if max_scroll > 0.0 {
        (scroll / max_scroll).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (
        Rect::from_min_size(
            pos2(track.left(), track.top() + travel * t),
            vec2(track.width(), thumb_h),
        ),
        max_scroll,
    )
}

fn vertical_scroll_at(track: Rect, y: f32, content_h: f32) -> f32 {
    let (thumb, max_scroll) = vertical_thumb(track, 0.0, content_h);
    let travel = (track.height() - thumb.height()).max(0.0);
    if max_scroll <= 0.0 || travel <= 1e-3 {
        return 0.0;
    }
    let t = ((y - track.top() - thumb.height() * 0.5) / travel).clamp(0.0, 1.0);
    t * max_scroll
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vertical_thumb_clamps_to_track() {
        let track = Rect::from_min_size(pos2(0.0, 10.0), vec2(14.0, 200.0));
        let (thumb, max_scroll) = vertical_thumb(track, 999.0, 1000.0);
        assert_eq!(max_scroll, 800.0);
        assert!((thumb.bottom() - track.bottom()).abs() < 1e-3);
        let (thumb, _) = vertical_thumb(track, 0.0, 1000.0);
        assert!((thumb.top() - track.top()).abs() < 1e-3);
    }

    #[test]
    fn vertical_scroll_at_round_trips() {
        let track = Rect::from_min_size(pos2(0.0, 10.0), vec2(14.0, 200.0));
        let scroll = vertical_scroll_at(track, track.center().y, 1000.0);
        assert!((scroll - 400.0).abs() < 1.0);
    }
}
