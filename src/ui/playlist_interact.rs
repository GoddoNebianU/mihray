use super::playlist_edit::{ClipDrag, DragMode};
use super::playlist_geometry::{
    beat_at, clip_rect, clip_thumbnail_rects, row_index_at, snap_beat, ROW_H,
    THUMBNAIL_MAX_NOTES,
};
use super::playlist_model::RowData;
use super::playlist_paint;
use super::theme;
use crate::ui::clip_color;
use crate::DawApp;
use eframe::egui::{
    self, pos2, vec2, Align2, CursorIcon, FontId, Id, Rect, Sense, Stroke,
};

const EDGE_SLOP: f32 = 7.0;

pub struct Layout {
    pub lane: Rect,
    pub gutter: Rect,
    pub ruler: Rect,
    pub scroll_y: f32,
    pub left_beat: f64,
    pub ppb: f32,
}

#[derive(Default)]
pub struct Actions {
    pub select_track: Option<usize>,
    pub select_clip: Option<(usize, usize)>,
    pub clear_clip: bool,
    pub open_pattern: Option<u32>,
    pub clip_props: Option<(usize, usize)>,
    pub duplicate_clip: Option<(usize, usize)>,
    pub delete_clip: Option<(usize, usize)>,
    pub track_props: Option<usize>,
    pub delete_track: Option<usize>,
    pub toggle_mute: Option<usize>,
    pub toggle_solo: Option<usize>,
    pub new_drag: Option<ClipDrag>,
    pub drag_stopped: bool,
    pub seek_seconds: Option<f64>,
    pub place_clip: Option<(usize, u32, f64)>,
}

pub fn interact(
    app: &DawApp,
    ui: &mut egui::Ui,
    rows: &[RowData],
    layout: &Layout,
    bpm: f64,
) -> Actions {
    let lane = layout.lane;
    let gutter = layout.gutter;
    let painter = ui.painter();
    let mut actions = Actions::default();

    let lane_response = ui.interact(lane, Id::new("playlist-lane"), Sense::click());
    let ruler_response = ui.interact(layout.ruler, Id::new("playlist-ruler"), Sense::click());
    let mut hover_clip = false;

    for row in rows {
        let top = lane.top() - layout.scroll_y + row.index as f32 * ROW_H;
        let gutter_row =
            Rect::from_min_max(pos2(gutter.left(), top), pos2(gutter.right(), top + ROW_H));
        if gutter_row.intersects(gutter) {
            playlist_paint::paint_gutter_row(painter, app, row, gutter_row, gutter);
            let row_response = ui.interact(
                gutter_row.intersect(gutter),
                Id::new(("track-row", row.id)),
                Sense::click(),
            );
            if row_response.clicked() {
                actions.select_track = Some(row.index);
                actions.clear_clip = true;
            }
            if row_response.double_clicked() {
                actions.track_props = Some(row.index);
            }
            row_response.context_menu(|ui| {
                if ui.button("轨道属性…").clicked() {
                    actions.track_props = Some(row.index);
                    ui.close();
                }
                if ui.button("删除轨道").clicked() {
                    actions.delete_track = Some(row.index);
                    ui.close();
                }
            });

            let mute_rect = Rect::from_min_size(
                pos2(gutter_row.right() - 54.0, gutter_row.top() + 9.0),
                vec2(22.0, 18.0),
            );
            let solo_rect = Rect::from_min_size(
                pos2(gutter_row.right() - 28.0, gutter_row.top() + 9.0),
                vec2(22.0, 18.0),
            );
            if ui
                .interact(mute_rect, Id::new(("track-mute", row.id)), Sense::click())
                .clicked()
            {
                actions.toggle_mute = Some(row.index);
            }
            if ui
                .interact(solo_rect, Id::new(("track-solo", row.id)), Sense::click())
                .clicked()
            {
                actions.toggle_solo = Some(row.index);
            }
        }

        for clip_row in &row.clips {
            let rect = clip_rect(
                clip_row.clip.start,
                clip_row.len,
                lane.left(),
                top + 4.0,
                layout.left_beat,
                layout.ppb,
                ROW_H - 8.0,
            );
            let visible_rect = rect.intersect(lane);
            if visible_rect.width() <= 0.0 || visible_rect.height() <= 0.0 {
                continue;
            }
            let selected = app.selected_clip == Some((row.index, clip_row.index));
            let color = clip_color(&app.project, row.linked_channel, clip_row.clip.pattern);
            let muted = clip_row.clip.muted;
            let fill = if muted {
                color.gamma_multiply(0.16)
            } else {
                color.gamma_multiply(0.32)
            };
            let body_painter = painter.with_clip_rect(lane);
            body_painter.rect_filled(rect, 0.0, fill);
            if let Some(parsed) = app.patterns.get(&clip_row.clip.pattern) {
                let note_color = if muted {
                    theme::color::TEXT_MUTED
                } else {
                    theme::color::TEXT
                };
                for bar in clip_thumbnail_rects(
                    rect,
                    visible_rect,
                    &parsed.notes,
                    clip_row.clip.offset,
                    clip_row.len,
                    THUMBNAIL_MAX_NOTES,
                ) {
                    body_painter.rect_filled(bar, 0.0, note_color);
                }
            }
            body_painter.rect_stroke(
                rect,
                0.0,
                Stroke::new(
                    if selected { 2.0 } else { 1.0 },
                    if selected {
                        theme::color::ACCENT
                    } else {
                        color.gamma_multiply(0.9)
                    },
                ),
                egui::StrokeKind::Inside,
            );
            let name = app
                .project
                .patterns
                .iter()
                .find(|pattern| pattern.id == clip_row.clip.pattern)
                .map(|pattern| pattern.name.as_str())
                .unwrap_or("?");
            let text_painter = painter.with_clip_rect(rect.intersect(lane));
            text_painter.text(
                pos2(rect.left() + 6.0, rect.top() + 5.0),
                Align2::LEFT_TOP,
                name,
                FontId::proportional(11.0),
                theme::color::TEXT,
            );
            if clip_row.clip.muted {
                text_painter.text(
                    pos2(rect.right() - 6.0, rect.top() + 5.0),
                    Align2::RIGHT_TOP,
                    "M",
                    FontId::proportional(10.0),
                    theme::color::TEXT_SECONDARY,
                );
            }

            let response = ui.interact(
                visible_rect,
                Id::new(("clip", row.id, clip_row.index)),
                Sense::click_and_drag(),
            );
            let edge_slop = EDGE_SLOP.min(rect.width() * 0.25);
            if response.hovered() {
                hover_clip = true;
                let cursor = if let Some(pos) = ui.input(|input| input.pointer.hover_pos()) {
                    if (pos.x - rect.left()).abs() <= edge_slop
                        || (rect.right() - pos.x).abs() <= edge_slop
                    {
                        CursorIcon::ResizeHorizontal
                    } else {
                        CursorIcon::PointingHand
                    }
                } else {
                    CursorIcon::PointingHand
                };
                ui.ctx().set_cursor_icon(cursor);
            }
            if response.clicked() {
                actions.select_clip = Some((row.index, clip_row.index));
                actions.select_track = Some(row.index);
            }
            if response.double_clicked() {
                actions.open_pattern = Some(clip_row.clip.pattern);
            }
            if response.drag_started() {
                if let Some(pos) = response.interact_pointer_pos() {
                    let press_x = ui
                        .input(|input| input.pointer.press_origin())
                        .map_or(pos.x, |press| press.x);
                    let mode = if (press_x - rect.left()).abs() <= edge_slop {
                        DragMode::TrimLeft
                    } else if (rect.right() - press_x).abs() <= edge_slop {
                        DragMode::TrimRight
                    } else {
                        DragMode::Move
                    };
                    actions.new_drag = Some(ClipDrag {
                        track: row.index,
                        clip: clip_row.index,
                        mode,
                        origin: clip_row.clip.clone(),
                        grab_beat: beat_at(press_x, lane.left(), layout.left_beat, layout.ppb),
                    });
                    actions.select_clip = Some((row.index, clip_row.index));
                    actions.select_track = Some(row.index);
                }
            }
            if response.drag_stopped() {
                actions.drag_stopped = true;
            }
            response.context_menu(|ui| {
                if ui.button("在钢琴卷帘中打开").clicked() {
                    actions.open_pattern = Some(clip_row.clip.pattern);
                    ui.close();
                }
                if ui.button("Clip 属性…").clicked() {
                    actions.clip_props = Some((row.index, clip_row.index));
                    ui.close();
                }
                if ui.button("复制").clicked() {
                    actions.duplicate_clip = Some((row.index, clip_row.index));
                    ui.close();
                }
                if ui.button("删除").clicked() {
                    actions.delete_clip = Some((row.index, clip_row.index));
                    ui.close();
                }
            });
        }
    }

    if ruler_response.clicked() {
        if let Some(pos) = ruler_response.interact_pointer_pos() {
            let beat = beat_at(pos.x, lane.left(), layout.left_beat, layout.ppb).max(0.0);
            actions.seek_seconds = Some(beat * 60.0 / bpm);
        }
    }

    if lane_response.clicked() && !hover_clip {
        if let Some(pos) = lane_response.interact_pointer_pos() {
            if let Some(index) = row_index_at(pos.y, lane.top(), layout.scroll_y, ROW_H)
                .filter(|index| *index < rows.len())
            {
                actions.select_track = Some(index);
                actions.clear_clip = true;
                if let Some(pattern) = app.selected_pattern {
                    let alt = ui.input(|input| input.modifiers.alt);
                    let raw = beat_at(pos.x, lane.left(), layout.left_beat, layout.ppb);
                    let beat = if alt {
                        raw.max(0.0)
                    } else {
                        snap_beat(raw).max(0.0)
                    };
                    actions.place_clip = Some((index, pattern, beat));
                }
            }
        }
    }

    actions
}
