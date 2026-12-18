use super::*;

impl EditorState {
    // ---- 滚轮与缩放 -------------------------------------------------------

    pub(super) fn handle_wheel(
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
            self.left_beat = scrollbar_beat_at_x(track, pos.x, visible_beats, total_beats);
            self.clamp_view(view.grid);
        }
        Gesture::Scrollbar {
            start_left: self.left_beat,
            press_x: pos.x,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn handle_pointer(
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
                    let scroll = self.press_scrollbar(view, zones.hscroll, pos);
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
                    if let Some(index) =
                        hit_test_note(&self.notes, view, pos, self.selected_channel)
                    {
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

    pub(super) fn step_gesture(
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
                    if let Some(index) =
                        hit_test_note(&self.notes, view, pos, self.selected_channel)
                    {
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

    pub(super) fn press_grid(&mut self, view: View, pos: Pos2, pointer: &PointerFrame) {
        let bypass = pointer.modifiers.alt;
        let key = view.key_at(pos.y).clamp(0, 127) as u8;
        let hit = hit_test_note(&self.notes, view, pos, self.selected_channel);

        match self.tool {
            Tool::Draw => {
                if let Some(index) = hit {
                    if pointer.modifiers.ctrl
                        || pointer.modifiers.command
                        || pointer.modifiers.shift
                    {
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

    pub(super) fn begin_move(&mut self, pos: Pos2) {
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

    pub(super) fn begin_resize(&mut self, pos: Pos2) {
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
    pub(super) fn clone_selection(&mut self) -> bool {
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

    pub(super) fn release_held_key(&mut self) -> bool {
        let Some(key) = self.held_key.take() else {
            return false;
        };
        self.preview_off_queue.push(key);
        self.last_preview = None;
        true
    }

    pub(super) fn press_key(&mut self, view: View, pos: Pos2, time: f64) {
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
    pub(super) fn erase_at(&mut self, view: View, pos: Pos2) -> bool {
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

    pub(super) fn emit_preview(&mut self, key: u8, velocity: u8, time: f64) {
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
}
