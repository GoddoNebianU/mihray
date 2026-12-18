use super::*;

impl EditorState {
    // ---- 选择 -------------------------------------------------------------

    pub(super) fn active_indices(&self) -> Vec<usize> {
        let mut indices: Vec<usize> = if self.selection.is_empty() {
            self.selected.into_iter().collect()
        } else {
            self.selection.clone()
        };
        indices.retain(|index| {
            self.notes
                .get(*index)
                .is_some_and(|note| note.channel == self.selected_channel)
        });
        indices.sort_unstable();
        indices.dedup();
        indices
    }

    /// 活动通道的全部音符索引（无选择时供“切开全部”使用）。
    fn active_channel_indices(&self) -> Vec<usize> {
        self.notes
            .iter()
            .enumerate()
            .filter(|(_, note)| note.channel == self.selected_channel)
            .map(|(index, _)| index)
            .collect()
    }

    pub(super) fn set_selection(&mut self, selection: Vec<usize>) {
        let mut seen = vec![false; self.notes.len()];
        let mut filtered = Vec::with_capacity(selection.len());
        for index in selection {
            if let Some(slot) = seen.get_mut(index) {
                if !*slot {
                    *slot = true;
                    filtered.push(index);
                }
            }
        }
        self.selected = filtered.last().copied();
        self.selection = filtered;
    }

    pub(super) fn clear_selection(&mut self) {
        self.selection.clear();
        self.selected = None;
    }

    pub(super) fn select_all(&mut self) {
        let all: Vec<usize> = (0..self.notes.len()).collect();
        self.set_selection(all);
    }

    pub(super) fn toggle_selection(&mut self, index: usize) {
        if index >= self.notes.len() {
            return;
        }
        if let Some(position) = self.selection.iter().position(|item| *item == index) {
            self.selection.remove(position);
        } else {
            self.selection.push(index);
        }
        self.selected = self.selection.last().copied();
    }

    // ---- 撤销/重做 --------------------------------------------------------

    pub(super) fn undo(&mut self) -> bool {
        let current = self.snapshot();
        if let Some(snapshot) = self.history.undo(current) {
            self.restore_snapshot(snapshot);
            true
        } else {
            false
        }
    }

    pub(super) fn redo(&mut self) -> bool {
        let current = self.snapshot();
        if let Some(snapshot) = self.history.redo(current) {
            self.restore_snapshot(snapshot);
            true
        } else {
            false
        }
    }

    pub(super) fn cancel_gesture(&mut self) {
        self.gesture = None;
        self.gesture_snapshot = None;
        self.gesture_dirty = false;
        self.props = None;
    }

    pub(super) fn begin_gesture(&mut self, gesture: Gesture) {
        self.gesture = Some(gesture);
        self.gesture_snapshot = Some(self.snapshot());
        self.gesture_dirty = false;
    }

    /// 结束手势：只有确实修改过才压入一份撤销快照。返回是否产生修改。
    pub(super) fn end_gesture(&mut self) -> bool {
        let dirty = self.gesture_dirty;
        let snapshot = self.gesture_snapshot.take();
        self.gesture = None;
        self.gesture_dirty = false;
        let Some(snapshot) = snapshot else {
            return false;
        };
        if !dirty || self.snapshot_matches(&snapshot) {
            return false;
        }
        self.history.record(snapshot);
        true
    }

    fn snapshot_matches(&self, snapshot: &Snapshot) -> bool {
        self.ppq == snapshot.ppq && self.notes == snapshot.notes
    }

    // ---- 快捷键 -----------------------------------------------------------

    pub(super) fn handle_shortcuts(&mut self, ui: &egui::Ui) -> bool {
        if ui.ctx().text_edit_focused() || self.gesture.is_some() || self.props.is_some() {
            return false;
        }

        let mut changed = false;

        for tool in ALL_TOOLS {
            let pressed = ui.input_mut(|input| input.consume_key(Modifiers::NONE, tool.shortcut()));
            if pressed {
                self.tool = tool;
            }
        }

        if ui.input_mut(|input| input.consume_key(Modifiers::CTRL, Key::A)) {
            self.select_all();
        }
        if ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape))
            || ui.input_mut(|input| input.consume_key(Modifiers::CTRL, Key::D))
        {
            self.clear_selection();
        }

        let delete_pressed = ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Delete))
            || ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Backspace));
        if delete_pressed {
            changed |= self.delete_selection();
        }

        if ui.input_mut(|input| input.consume_key(Modifiers::CTRL, Key::G)) {
            changed |= self.glue_selection();
        }
        if ui.input_mut(|input| input.consume_key(Modifiers::CTRL, Key::B)) {
            changed |= self.clone_selection();
        }
        if ui.input_mut(|input| input.consume_key(Modifiers::CTRL, Key::U)) {
            changed |= self.chop_selection();
        }
        if ui.input_mut(|input| input.consume_key(Modifiers::CTRL, Key::Q)) {
            changed |= self.quantize_selection();
        }

        let fine = 1.0 / 32.0;
        let step = if self.snap > 0.0 { self.snap } else { fine };
        let mut nudge: Option<(f64, i16)> = None;
        if ui.input_mut(|input| input.consume_key(Modifiers::ALT, Key::ArrowLeft)) {
            nudge = Some((-fine, 0));
        } else if ui.input_mut(|input| input.consume_key(Modifiers::ALT, Key::ArrowRight)) {
            nudge = Some((fine, 0));
        } else if ui.input_mut(|input| input.consume_key(Modifiers::SHIFT, Key::ArrowUp)) {
            nudge = Some((0.0, 12));
        } else if ui.input_mut(|input| input.consume_key(Modifiers::SHIFT, Key::ArrowDown)) {
            nudge = Some((0.0, -12));
        } else if ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::ArrowLeft)) {
            nudge = Some((-step, 0));
        } else if ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::ArrowRight)) {
            nudge = Some((step, 0));
        } else if ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::ArrowUp)) {
            nudge = Some((0.0, 1));
        } else if ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::ArrowDown)) {
            nudge = Some((0.0, -1));
        }
        if let Some((dx, dy)) = nudge {
            changed |= self.nudge_selection(dx, dy);
        }

        changed
    }

    pub(super) fn delete_selection(&mut self) -> bool {
        let indices = self.active_indices();
        if indices.is_empty() {
            return false;
        }
        self.history.record(self.snapshot());
        for index in indices.into_iter().rev() {
            if index < self.notes.len() {
                self.notes.remove(index);
            }
        }
        self.clear_selection();
        true
    }

    fn nudge_selection(&mut self, dx: f64, dy: i16) -> bool {
        if dx == 0.0 && dy == 0 {
            return false;
        }
        let indices = self.active_indices();
        if indices.is_empty() {
            return false;
        }
        let min_start = indices
            .iter()
            .filter_map(|index| self.notes.get(*index).map(|note| note.start))
            .fold(f64::INFINITY, f64::min);
        let dx = if min_start.is_finite() {
            dx.max(-min_start)
        } else {
            dx
        };
        if dx == 0.0 && dy == 0 {
            return false;
        }

        let snapshot = self.snapshot();
        let mut moved = false;
        for index in indices {
            let Some(note) = self.notes.get_mut(index) else {
                continue;
            };
            let new_start = (note.start + dx).max(0.0);
            let new_key = (note.key as i32 + dy as i32).clamp(0, 127) as u8;
            if (new_start - note.start).abs() > 1e-9 {
                note.start = new_start;
                moved = true;
            }
            if new_key != note.key {
                note.key = new_key;
                moved = true;
            }
        }
        if moved {
            self.history.record(snapshot);
        }
        moved
    }

    fn glue_selection(&mut self) -> bool {
        let indices = self.active_indices();
        if indices.len() < 2 {
            return false;
        }
        let snapshot = self.snapshot();
        if glue_notes(&mut self.notes, &indices) {
            self.history.record(snapshot);
            self.clear_selection();
            true
        } else {
            false
        }
    }

    fn chop_selection(&mut self) -> bool {
        let mut indices = self.active_indices();
        if indices.is_empty() {
            indices = self.active_channel_indices();
        }
        if indices.is_empty() {
            return false;
        }
        let step = if self.snap > 0.0 { self.snap } else { 1.0 };
        let snapshot = self.snapshot();
        if chop_notes(&mut self.notes, &indices, step) {
            self.history.record(snapshot);
            self.clear_selection();
            true
        } else {
            false
        }
    }

    fn quantize_selection(&mut self) -> bool {
        if self.snap <= 0.0 {
            return false;
        }
        let indices = self.active_indices();
        if indices.is_empty() {
            return false;
        }
        let snapshot = self.snapshot();
        if quantize_notes(&mut self.notes, &indices, self.snap) {
            self.history.record(snapshot);
            true
        } else {
            false
        }
    }
}
