use super::*;

impl EditorState {
    // ---- 绘制 -------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint_canvas(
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
        ui.painter().rect_filled(zones.area, 0.0, color::BG);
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
        painter.rect_filled(zones.hscroll, 0.0, color::BG);
        let track = Rect::from_min_max(
            Pos2::new(zones.hscroll.left(), zones.hscroll.top() + 3.0),
            Pos2::new(zones.hscroll.right(), zones.hscroll.bottom() - 3.0),
        );
        painter.rect_filled(track, 0.0, piano::LANE_BG);
        painter.rect_stroke(
            track,
            0.0,
            Stroke::new(1.0, piano::ANCHOR),
            StrokeKind::Inside,
        );

        let visible_beats = (view.grid.width() / view.ppb) as f64;
        let thumb = scrollbar_thumb_rect(track, self.left_beat, visible_beats, self.total_beats());
        let hovered = ui.rect_contains_pointer(zones.hscroll);
        let dragging = matches!(self.gesture, Some(Gesture::Scrollbar { .. }));
        let fill = if dragging || hovered {
            piano::SPLITTER_HOVER
        } else {
            color::BORDER_STRONG
        };
        painter.rect_filled(thumb, 0.0, fill);
    }

    fn paint_ruler(&self, ui: &egui::Ui, zones: &Zones, view: View, playhead_beats: f64) {
        let painter = ui.painter().with_clip_rect(zones.ruler);
        painter.rect_filled(zones.ruler, 0.0, piano::RULER_BG);
        painter.line_segment(
            [zones.ruler.left_bottom(), zones.ruler.right_bottom()],
            Stroke::new(1.0, color::BORDER),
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
                    color::TEXT_MUTED
                } else {
                    color::BORDER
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
                        color::TEXT_MUTED,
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
                    Stroke::new(2.0, color::PLAYHEAD),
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
        painter.rect_filled(zones.grid, 0.0, piano::GRID_BG);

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
            let mut fill = if black {
                piano::ROW_BLACK
            } else {
                piano::ROW_WHITE
            };
            if hover_key == Some(key) {
                fill = fill.gamma_multiply(1.22);
            }
            painter.rect_filled(row, 0.0, fill);

            let strong = key.rem_euclid(12) == 0 || key.rem_euclid(12) == 5;
            painter.line_segment(
                [row.left_bottom(), row.right_bottom()],
                Stroke::new(
                    1.0,
                    if strong {
                        piano::ROW_LINE_STRONG
                    } else {
                        piano::ROW_LINE
                    },
                ),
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
                (1.2, piano::BAR_LINE)
            } else if is_beat {
                (1.0, piano::BEAT_LINE)
            } else {
                (1.0, piano::SUB_LINE)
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
            Stroke::new(1.0, piano::ANCHOR),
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
                painter.rect_stroke(
                    rect,
                    0.0,
                    Stroke::new(1.0, piano::NOTE_BORDER),
                    StrokeKind::Inside,
                );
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
            Stroke::new(1.5, color::PLAYHEAD),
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
        painter.rect_filled(zones.keys, 0.0, color::BG);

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
                piano::WHITE_KEY.gamma_multiply(0.9)
            } else {
                piano::WHITE_KEY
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
                    piano::BLACK_KEY.gamma_multiply(1.6)
                } else {
                    piano::BLACK_KEY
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
                    Stroke::new(1.0, piano::ANCHOR),
                );
            }
            painter.line_segment(
                [row.left_bottom(), row.right_bottom()],
                Stroke::new(1.0, color::BORDER_STRONG),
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
                        piano::BLACK_KEY_TEXT
                    } else {
                        piano::WHITE_KEY_TEXT
                    },
                );
            }
            key -= 1;
        }

        painter.line_segment(
            [zones.keys.right_top(), zones.keys.right_bottom()],
            Stroke::new(1.5, piano::ANCHOR),
        );
    }

    fn paint_splitter(&self, ui: &egui::Ui, zones: &Zones) {
        let painter = ui.painter().with_clip_rect(zones.area);
        let hovered = self.show_velocity && ui.rect_contains_pointer(zones.splitter);
        painter.rect_filled(
            zones.splitter,
            0.0,
            if hovered {
                piano::SPLITTER_HOVER
            } else {
                piano::SPLITTER_BG
            },
        );
        painter.line_segment(
            [zones.splitter.left_top(), zones.splitter.right_top()],
            Stroke::new(1.0, piano::ANCHOR),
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
                    color::TEXT
                } else {
                    color::TEXT_MUTED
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
        painter.rect_filled(zones.velocity_label, 0.0, color::BG);
        painter.rect_filled(zones.velocity, 0.0, piano::LANE_BG);
        painter.line_segment(
            [zones.velocity.left_top(), zones.velocity.right_top()],
            Stroke::new(1.0, piano::ANCHOR),
        );
        painter.line_segment(
            [
                zones.velocity_label.right_top(),
                zones.velocity_label.right_bottom(),
            ],
            Stroke::new(1.0, piano::ANCHOR),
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
                        piano::GUIDE_STRONG
                    } else {
                        piano::GUIDE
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
            color::TEXT_MUTED,
        );
        if let Some(index) = hovered_velocity {
            if let Some(note) = self.notes.get(index) {
                painter.text(
                    zones.velocity_label.left_top() + Vec2::new(8.0, 22.0),
                    Align2::LEFT_TOP,
                    format!("{}", note.velocity),
                    FontId::proportional(11.0),
                    color::TEXT_SECONDARY,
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
                painter.rect_filled(rect, 0.0, piano::OVERLAY_FILL);
                painter.rect_stroke(
                    rect,
                    0.0,
                    Stroke::new(1.0, piano::OVERLAY_STROKE),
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
                                piano::CUT_ACTIVE
                            } else {
                                piano::CUT_IDLE
                            },
                        ),
                    );
                }
            }
        }
    }
}
