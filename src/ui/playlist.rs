use super::playlist_edit::{self, ClipDrag};
use super::playlist_geometry::{beat_at, zoom_left, DEFAULT_PPB, MAX_PPB, MIN_PPB, ROW_H};
use super::playlist_model::build_rows;
use super::playlist_scroll::ScrollState;
use super::{playlist_interact, playlist_nav, playlist_paint, playlist_scroll};
use crate::{transport_bpm, DawApp};
use eframe::egui::{self, pos2, Rect, Sense};
use mihray::arrangement;
use mihray::project::Clip;

const GUTTER_W: f32 = 168.0;
const RULER_H: f32 = 26.0;
const HSCROLL_H: f32 = 14.0;
const VSCROLL_W: f32 = 14.0;

pub struct PlaylistState {
    pub left_beat: f64,
    pub ppb: f32,
    pub scroll_y: f32,
    pub drag: Option<ClipDrag>,
    pub scroll: ScrollState,
    last_lane: Option<Rect>,
}

impl Default for PlaylistState {
    fn default() -> Self {
        Self::new()
    }
}

impl PlaylistState {
    pub fn new() -> Self {
        Self {
            left_beat: 0.0,
            ppb: DEFAULT_PPB,
            scroll_y: 0.0,
            drag: None,
            scroll: ScrollState::default(),
            last_lane: None,
        }
    }

    pub fn reset_view(&mut self) {
        *self = Self::new();
    }

    pub fn zoom_by(&mut self, factor: f32) {
        let new_ppb = (self.ppb * factor).clamp(MIN_PPB, MAX_PPB);
        if let Some(lane) = self.last_lane {
            let anchor = lane.center().x;
            self.left_beat = zoom_left(self.left_beat, self.ppb, new_ppb, anchor, lane.left());
        }
        self.ppb = new_ppb;
    }

    pub fn fit(&mut self, total_beats: f64) {
        let Some(lane) = self.last_lane else {
            return;
        };
        if lane.width() <= 1.0 || total_beats <= 0.0 {
            return;
        }
        self.ppb = (lane.width() / total_beats as f32).clamp(MIN_PPB, MAX_PPB);
        self.left_beat = 0.0;
        self.scroll_y = 0.0;
    }
}

pub fn show(app: &mut DawApp, ui: &mut egui::Ui) {
    let total_beats = arrangement::timeline_end_beats(&app.project, &app.patterns);
    playlist_edit::toolbar(app, ui, total_beats);

    let (area, _) = ui.allocate_exact_size(ui.available_size(), Sense::hover());
    if area.width() < GUTTER_W + VSCROLL_W + 40.0 || area.height() < RULER_H + HSCROLL_H + 40.0 {
        return;
    }
    ui.painter().rect_filled(area, 0.0, playlist_paint::BG);

    let lane_left = area.left() + GUTTER_W;
    let lane_right = area.right() - VSCROLL_W;
    let ruler = Rect::from_min_max(
        pos2(lane_left, area.top()),
        pos2(lane_right, area.top() + RULER_H),
    );
    let body = Rect::from_min_max(
        pos2(area.left(), area.top() + RULER_H),
        pos2(area.right(), area.bottom() - HSCROLL_H),
    );
    let lane = Rect::from_min_max(pos2(lane_left, body.top()), pos2(lane_right, body.bottom()));
    let gutter = Rect::from_min_max(body.min, pos2(lane_left, body.bottom()));
    let hscroll = Rect::from_min_max(
        pos2(lane_left, area.bottom() - HSCROLL_H),
        pos2(lane_right, area.bottom()),
    );
    let vscroll = Rect::from_min_max(
        pos2(lane_right, body.top()),
        pos2(area.right(), body.bottom()),
    );
    app.playlist.last_lane = Some(lane);

    playlist_nav::handle_wheel(app, ui, area, lane_left);
    playlist_nav::clamp_view(app, lane, total_beats);

    let visible = playlist_nav::visible_beats(app, lane);
    let total = playlist_nav::total_timeline_beats(total_beats, visible);

    let mut drag_changed = false;
    let mut drag_finished = false;
    if let Some(drag) = app.playlist.drag.clone() {
        let primary_down = ui.input(|input| input.pointer.primary_down());
        if primary_down {
            if let Some(pos) = ui.input(|input| input.pointer.interact_pos()) {
                let beat = beat_at(pos.x, lane_left, app.playlist.left_beat, app.playlist.ppb);
                let alt = ui.input(|input| input.modifiers.alt);
                drag_changed = playlist_edit::apply_drag(app, &drag, beat, alt);
            }
        } else {
            app.playlist.drag = None;
            drag_finished = true;
        }
    }

    let rows = build_rows(app);

    let bpm = transport_bpm(app.project.bpm);
    let playhead_beat = app.engine.position() * bpm / 60.0;
    {
        let painter = ui.painter();
        playlist_paint::ruler_background(painter, ruler);
        playlist_paint::gutter_background(painter, gutter);
        playlist_paint::paint_ruler(
            painter,
            ruler,
            app.playlist.left_beat,
            app.playlist.ppb,
            visible,
        );
        for row in &rows {
            let top = lane.top() - app.playlist.scroll_y + row.index as f32 * ROW_H;
            playlist_paint::paint_row(painter, lane, row.index, top);
        }
        playlist_paint::paint_grid(
            painter,
            lane,
            app.playlist.left_beat,
            app.playlist.ppb,
            visible,
        );
        if rows.is_empty() {
            playlist_paint::paint_empty_lane(painter, lane);
        }
    }

    let layout = playlist_interact::Layout {
        lane,
        gutter,
        ruler,
        scroll_y: app.playlist.scroll_y,
        left_beat: app.playlist.left_beat,
        ppb: app.playlist.ppb,
    };
    let actions = playlist_interact::interact(app, ui, &rows, &layout, bpm);

    let painter = ui.painter();
    playlist_paint::paint_playhead(
        painter,
        lane,
        ruler,
        playhead_beat,
        app.playlist.left_beat,
        app.playlist.ppb,
    );
    playlist_scroll::handle_hscroll(
        &mut app.playlist.left_beat,
        &mut app.playlist.scroll,
        ui,
        hscroll,
        visible,
        total,
    );
    playlist_scroll::handle_vscroll(
        &mut app.playlist.scroll_y,
        &mut app.playlist.scroll,
        ui,
        vscroll,
        rows.len() as f32 * ROW_H,
    );

    let mut schedule_dirty = drag_changed;
    let mut persist_dirty = false;
    if let Some(drag) = actions.new_drag {
        app.playlist.drag = Some(drag);
    }
    if drag_finished || actions.drag_stopped {
        app.playlist.drag = None;
        persist_dirty = true;
    }
    if let Some(index) = actions.select_track {
        app.selected_track = Some(index);
    }
    if let Some((track, clip)) = actions.select_clip {
        app.selected_track = Some(track);
        app.selected_clip = Some((track, clip));
    } else if actions.clear_clip {
        app.selected_clip = None;
    }
    if let Some(index) = actions.toggle_mute {
        if let Some(track) = app.project.tracks.get_mut(index) {
            track.muted = !track.muted;
            schedule_dirty = true;
            persist_dirty = true;
        }
    }
    if let Some(index) = actions.toggle_solo {
        if let Some(track) = app.project.tracks.get_mut(index) {
            track.solo = !track.solo;
            schedule_dirty = true;
            persist_dirty = true;
        }
    }
    if let Some((track, pattern, beat)) = actions.place_clip {
        if let Some(row) = app.project.tracks.get_mut(track) {
            row.clips.push(Clip {
                pattern,
                start: beat,
                length: None,
                offset: 0.0,
                muted: false,
            });
            app.selected_clip = Some((track, row.clips.len() - 1));
            schedule_dirty = true;
            persist_dirty = true;
        }
    }
    if let Some((track, clip)) = actions.duplicate_clip {
        if playlist_edit::duplicate_clip(app, track, clip) {
            schedule_dirty = true;
            persist_dirty = true;
        }
    }
    if let Some((track, clip)) = actions.delete_clip {
        if let Some(row) = app.project.tracks.get_mut(track) {
            if clip < row.clips.len() {
                row.clips.remove(clip);
                app.selected_clip = None;
                schedule_dirty = true;
                persist_dirty = true;
            }
        }
    }
    if let Some(index) = actions.delete_track {
        app.delete_track(index);
    }
    if let Some(index) = actions.track_props {
        app.open_track_dialog(index);
    }
    if let Some((track, clip)) = actions.clip_props {
        app.open_clip_dialog(track, clip);
    }
    if let Some(pattern) = actions.open_pattern {
        app.open_editor(pattern);
    }
    if let Some(seconds) = actions.seek_seconds {
        app.engine.seek(seconds.max(0.0));
    }
    if schedule_dirty {
        app.apply_schedule();
    }
    if persist_dirty {
        app.persist();
    }
}
