use super::playlist_geometry::{effective_len, snap_beat, MIN_CLIP_BEATS, MIN_PATTERN_BEATS};
use super::theme::color;
use super::widgets::{controls, panel};
use crate::DawApp;
use eframe::egui::{self, RichText};
use mihray::project::Clip;

const BEAT_EPSILON: f64 = 1e-9;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DragMode {
    Move,
    TrimLeft,
    TrimRight,
}

#[derive(Clone, Debug)]
pub struct ClipDrag {
    pub track: usize,
    pub clip: usize,
    pub mode: DragMode,
    pub origin: Clip,
    pub grab_beat: f64,
}

pub fn toolbar(app: &mut DawApp, ui: &mut egui::Ui, total_beats: f64) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new("播放列表")
                .size(super::theme::FONT_HEADING)
                .color(color::TEXT),
        );
        ui.add_space(super::theme::SPACE_XS);
        if controls::toolbar_button(ui, "+ 轨道").clicked() {
            app.add_track();
        }
        let can_clip = app.selected_track.is_some() && app.selected_pattern.is_some();
        if ui
            .add_enabled(
                can_clip,
                egui::Button::new("+ Clip").min_size(egui::vec2(0.0, super::theme::CONTROL_COMPACT)),
            )
            .clicked()
        {
            if let Err(error) = app.add_clip_to_selected() {
                app.error = Some(error);
            }
        }
        ui.separator();
        if controls::icon_button(ui, "−", "缩小").clicked() {
            app.playlist.zoom_by(0.8);
        }
        if controls::icon_button(ui, "+", "放大").clicked() {
            app.playlist.zoom_by(1.25);
        }
        if controls::toolbar_button(ui, "适应").clicked() {
            app.playlist.fit(total_beats.max(MIN_PATTERN_BEATS));
        }
        panel::numeric(ui, format!("{:.0} ppb", app.playlist.ppb));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if let Some(pattern) = app
                .selected_pattern
                .and_then(|id| app.project.patterns.iter().find(|pattern| pattern.id == id))
            {
                ui.label(
                    RichText::new(format!("画笔 {}", pattern.name))
                        .size(super::theme::FONT_SMALL)
                        .color(color::TEXT_SECONDARY),
                );
            } else {
                ui.label(
                    RichText::new("未选择 pattern")
                        .size(super::theme::FONT_SMALL)
                        .color(color::TEXT_MUTED),
                );
            }
        });
    });
    panel::hairline(ui);
}

pub fn apply_drag(app: &mut DawApp, drag: &ClipDrag, pointer_beat: f64, alt: bool) -> bool {
    let natural = app
        .patterns
        .get(&drag.origin.pattern)
        .map(|parsed| parsed.duration_beats)
        .unwrap_or(0.0);
    let Some(clip) = app
        .project
        .tracks
        .get_mut(drag.track)
        .and_then(|track| track.clips.get_mut(drag.clip))
    else {
        return false;
    };
    let before = clip.clone();
    let delta = pointer_beat - drag.grab_beat;
    let base_len = drag
        .origin
        .length
        .unwrap_or_else(|| (natural - drag.origin.offset).max(MIN_CLIP_BEATS));
    match drag.mode {
        DragMode::Move => {
            let raw = drag.origin.start + delta;
            clip.start = if alt { raw } else { snap_beat(raw) }.max(0.0);
            clip.length = drag.origin.length;
            clip.offset = drag.origin.offset;
        }
        DragMode::TrimRight => {
            let raw = drag.origin.start + base_len + delta;
            let end = if alt { raw } else { snap_beat(raw) };
            clip.start = drag.origin.start;
            clip.offset = drag.origin.offset;
            if (end - (drag.origin.start + base_len)).abs() < BEAT_EPSILON {
                clip.length = drag.origin.length;
            } else {
                clip.length = Some((end - drag.origin.start).max(MIN_CLIP_BEATS));
            }
        }
        DragMode::TrimLeft => {
            let old_end = drag.origin.start + base_len;
            let raw = drag.origin.start + delta;
            let start = if alt { raw } else { snap_beat(raw) }
                .clamp(0.0, (old_end - MIN_CLIP_BEATS).max(0.0));
            if (start - drag.origin.start).abs() < BEAT_EPSILON {
                clip.start = drag.origin.start;
                clip.offset = drag.origin.offset;
                clip.length = drag.origin.length;
            } else {
                clip.start = start;
                clip.offset = (drag.origin.offset + (start - drag.origin.start)).max(0.0);
                clip.length = Some((old_end - start).max(MIN_CLIP_BEATS));
            }
        }
    }
    *clip != before
}

pub fn duplicate_clip(app: &mut DawApp, track: usize, clip: usize) -> bool {
    let Some(origin) = app
        .project
        .tracks
        .get(track)
        .and_then(|row| row.clips.get(clip))
        .cloned()
    else {
        return false;
    };
    let pattern_len = app
        .patterns
        .get(&origin.pattern)
        .map(|parsed| parsed.duration_beats)
        .unwrap_or(0.0);
    let len = effective_len(&origin, pattern_len);
    let mut copy = origin;
    copy.start += len.max(MIN_CLIP_BEATS);
    let Some(row) = app.project.tracks.get_mut(track) else {
        return false;
    };
    row.clips.push(copy);
    app.selected_clip = Some((track, row.clips.len() - 1));
    true
}
