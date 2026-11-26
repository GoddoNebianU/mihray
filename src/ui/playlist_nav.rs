use super::playlist_geometry::{zoom_left, MAX_PPB, MIN_PATTERN_BEATS, MIN_PPB, ROW_H};
use crate::DawApp;
use eframe::egui::{self, Rect};

pub fn handle_wheel(app: &mut DawApp, ui: &egui::Ui, area: Rect, lane_left: f32) {
    let Some(pointer) = ui.input(|input| input.pointer.hover_pos()) else {
        return;
    };
    if !area.contains(pointer) {
        return;
    }
    let (scroll, zoom, modifiers, delta, middle_down) = ui.input(|input| {
        (
            input.smooth_scroll_delta(),
            input.zoom_delta(),
            input.modifiers,
            input.pointer.delta(),
            input.pointer.middle_down(),
        )
    });
    if modifiers.ctrl {
        let factor = if (zoom - 1.0).abs() > 1e-4 {
            zoom
        } else {
            (scroll.y * 0.01).exp()
        };
        if (factor - 1.0).abs() > 1e-4 {
            let new_ppb = (app.playlist.ppb * factor).clamp(MIN_PPB, MAX_PPB);
            app.playlist.left_beat = zoom_left(
                app.playlist.left_beat,
                app.playlist.ppb,
                new_ppb,
                pointer.x,
                lane_left,
            );
            app.playlist.ppb = new_ppb;
        }
        return;
    }
    if middle_down {
        app.playlist.left_beat -= f64::from(delta.x) / f64::from(app.playlist.ppb);
        app.playlist.scroll_y -= delta.y;
        return;
    }
    if modifiers.alt {
        app.playlist.scroll_y -= scroll.y;
        return;
    }
    if scroll != egui::Vec2::ZERO {
        let dx = if scroll.x.abs() > f32::EPSILON {
            scroll.x
        } else {
            scroll.y
        };
        app.playlist.left_beat -= f64::from(dx) / f64::from(app.playlist.ppb);
    }
}

pub fn clamp_view(app: &mut DawApp, lane: Rect, total_beats: f64) {
    let visible = visible_beats(app, lane);
    let total = total_timeline_beats(total_beats, visible);
    let max_left = (total - visible).max(0.0);
    app.playlist.left_beat = app.playlist.left_beat.clamp(0.0, max_left);
    let content_h = app.project.tracks.len() as f32 * ROW_H;
    let max_scroll = (content_h - lane.height()).max(0.0);
    app.playlist.scroll_y = app.playlist.scroll_y.clamp(0.0, max_scroll);
}

pub fn visible_beats(app: &DawApp, lane: Rect) -> f64 {
    (lane.width() / app.playlist.ppb).max(0.1) as f64
}

pub fn total_timeline_beats(total_beats: f64, visible: f64) -> f64 {
    (total_beats.max(MIN_PATTERN_BEATS) + 8.0).max(visible)
}
