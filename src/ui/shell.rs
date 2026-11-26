use crate::ui::MainView;
use crate::{transport_bpm, DawApp};
use eframe::egui;

impl DawApp {
    pub(crate) fn transport(&mut self, ui: &mut egui::Ui) {
        let open = self.project_path.is_some();
        ui.horizontal(|ui| {
            let label = if self.engine.is_playing() {
                "Pause"
            } else {
                "Play"
            };
            if ui.add_enabled(open, egui::Button::new(label)).clicked() {
                self.engine.toggle();
            }
            if ui.add_enabled(open, egui::Button::new("Stop")).clicked() {
                self.engine.stop();
            }
            let duration = self.engine.duration();
            let mut position = self.engine.position() as f32;
            if ui
                .add_enabled(
                    open,
                    egui::Slider::new(&mut position, 0.0..=duration.max(0.1) as f32)
                        .show_value(false),
                )
                .changed()
            {
                self.engine.seek(position as f64);
            }
            ui.label(format!(
                "{:.2} / {:.2}s | {}Hz",
                self.engine.position(),
                duration,
                self.engine.sample_rate()
            ));
            let mut looped = self.project.loop_playback;
            if ui
                .add_enabled(open, egui::Checkbox::new(&mut looped, "Loop"))
                .changed()
            {
                self.project.loop_playback = looped;
                self.engine.set_loop(looped);
                self.persist();
            }
            ui.separator();
            ui.label("BPM");
            let mut bpm = transport_bpm(self.project.bpm);
            let mut bpm_commit = false;
            let bpm_response = ui.add_enabled(
                open,
                egui::DragValue::new(&mut bpm)
                    .range(20.0..=400.0)
                    .speed(0.5)
                    .max_decimals(2),
            );
            if bpm_response.changed() {
                self.project.bpm = bpm;
                if let Some(editor) = self.editor.as_mut() {
                    editor.bpm = bpm;
                }
                self.apply_schedule();
                bpm_commit = !bpm_response.dragged();
            }
            if bpm_response.drag_stopped() {
                bpm_commit = true;
            }
            if bpm_commit {
                self.persist();
            }
        });
    }

    pub(crate) fn tabs(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if ui
                .selectable_label(
                    self.main_view == MainView::Playlist,
                    MainView::Playlist.label(),
                )
                .clicked()
            {
                self.switch_view(MainView::Playlist);
            }
            if ui
                .selectable_label(self.main_view == MainView::Mixer, MainView::Mixer.label())
                .clicked()
            {
                self.switch_view(MainView::Mixer);
            }
            if self.editor.is_some() {
                ui.separator();
                ui.label("钢琴卷帘");
                if ui.small_button("返回播放列表").clicked() {
                    self.switch_view(MainView::Playlist);
                }
            }
        });
    }

    pub(crate) fn welcome(&mut self, ui: &mut egui::Ui) {
        ui.vertical_centered(|ui| {
            ui.add_space(70.0);
            ui.heading("mihray");
            ui.add_space(6.0);
            ui.label("未打开工程");
            ui.add_space(18.0);
            if ui.button("新建工程…").clicked() {
                self.open_new_dialog();
            }
            if ui.button("打开工程…").clicked() {
                self.open_open_dialog();
            }
        });
    }
}
