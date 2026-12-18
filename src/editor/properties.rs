use super::*;

impl EditorState {
    pub(super) fn open_props(&mut self, index: usize, pos: Pos2) {
        if self.notes.get(index).is_none() {
            return;
        }
        self.set_selection(vec![index]);
        self.props = Some(NoteProps {
            index,
            snapshot: self.snapshot(),
            recorded: false,
            anchor: pos + Vec2::new(14.0, 10.0),
        });
    }

    pub(super) fn show_props_window(&mut self, ctx: &egui::Context) -> bool {
        let Some(mut props) = self.props.take() else {
            return false;
        };
        let mut open = true;
        let mut close_requested = false;
        let mut edited = false;

        egui::Window::new("音符属性")
            .id(egui::Id::new("mihray-note-props"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .frame(theme::frame_modal())
            .default_pos(props.anchor)
            .show(ctx, |ui| {
                let Some(note) = self.notes.get_mut(props.index) else {
                    close_requested = true;
                    return;
                };
                egui::Grid::new("mihray-note-props-grid")
                    .num_columns(2)
                    .spacing([10.0, 6.0])
                    .show(ui, |ui| {
                        ui.label("音高");
                        let mut key = note.key as i32;
                        if ui
                            .add(egui::DragValue::new(&mut key).range(0..=127).speed(0.2))
                            .changed()
                        {
                            note.key = key.clamp(0, 127) as u8;
                            edited = true;
                        }
                        ui.end_row();

                        ui.label("起点（拍）");
                        let mut start = note.start;
                        if ui
                            .add(
                                egui::DragValue::new(&mut start)
                                    .range(0.0..=1_000_000.0)
                                    .speed(0.01),
                            )
                            .changed()
                        {
                            note.start = start.max(0.0);
                            edited = true;
                        }
                        ui.end_row();

                        ui.label("长度（拍）");
                        let mut length = note.length;
                        if ui
                            .add(
                                egui::DragValue::new(&mut length)
                                    .range(0.001..=1_000_000.0)
                                    .speed(0.01),
                            )
                            .changed()
                        {
                            note.length = length.max(0.001);
                            edited = true;
                        }
                        ui.end_row();

                        ui.label("力度");
                        let mut velocity = note.velocity as i32;
                        if ui
                            .add(
                                egui::DragValue::new(&mut velocity)
                                    .range(1..=127)
                                    .speed(0.5),
                            )
                            .changed()
                        {
                            note.velocity = velocity.clamp(1, 127) as u8;
                            edited = true;
                        }
                        ui.end_row();
                    });
                if ui.button("关闭").clicked() {
                    close_requested = true;
                }
            });

        if edited {
            if !props.recorded {
                self.history.record(props.snapshot.clone());
                props.recorded = true;
            }
            if let Some(note) = self.notes.get(props.index) {
                self.last_length = note.length;
            }
        }

        if !open || close_requested {
            self.clear_selection();
        } else {
            self.props = Some(props);
        }

        edited
    }
}
