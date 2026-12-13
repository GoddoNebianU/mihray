use crate::ui::widgets::{controls, panel};
use crate::ui::{theme, MainView};
use crate::{transport_bpm, DawApp};
use eframe::egui::{self, RichText};
use theme::color;

impl DawApp {
    pub(crate) fn transport(&mut self, ui: &mut egui::Ui) {
        let open = self.project_path.is_some();
        ui.horizontal(|ui| {
            let play_label = if self.engine.is_playing() {
                "⏸ 暂停"
            } else {
                "▶ 播放"
            };
            if ui
                .add_enabled(
                    open,
                    egui::Button::new(play_label)
                        .min_size(egui::vec2(74.0, theme::CONTROL_H - 2.0)),
                )
                .clicked()
            {
                self.engine.toggle();
            }
            if ui
                .add_enabled(
                    open,
                    egui::Button::new("■ 停止")
                        .min_size(egui::vec2(66.0, theme::CONTROL_H - 2.0)),
                )
                .clicked()
            {
                self.engine.stop();
            }
            ui.add_space(theme::SPACE_SM);

            let duration = self.engine.duration();
            let mut position = self.engine.position() as f32;
            let mut seek_to = None;
            theme::frame_readout().show(ui, |ui| {
                ui.set_height(theme::CONTROL_H - 4.0);
                ui.horizontal(|ui| {
                    let readout = format!("{:.2} / {:.2}s", self.engine.position(), duration);
                    let readout_w = 118.0;
                    let slider_w = (ui.available_width() - readout_w - 92.0).max(120.0);
                    let response = ui.add_sized(
                        [slider_w, theme::CONTROL_COMPACT],
                        egui::Slider::new(&mut position, 0.0..=duration.max(0.1) as f32)
                            .show_value(false),
                    );
                    if response.changed() {
                        seek_to = Some(position as f64);
                    }
                    panel::numeric(ui, readout);
                    panel::numeric(
                        ui,
                        format!("{:.1} kHz", self.engine.sample_rate() as f64 / 1000.0),
                    );
                });
            });
            if let Some(seconds) = seek_to {
                self.engine.seek(seconds);
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let mut bpm = transport_bpm(self.project.bpm);
                let mut bpm_commit = false;
                let bpm_response = ui.add_sized(
                    [64.0, theme::CONTROL_H - 2.0],
                    egui::DragValue::new(&mut bpm)
                        .range(20.0..=400.0)
                        .speed(0.5)
                        .max_decimals(2),
                );
                let bpm_response =
                    bpm_response.on_hover_text("工程 BPM（播放、导出、标尺的唯一速度）");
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
                ui.label(
                    RichText::new("BPM")
                        .size(theme::FONT_SMALL)
                        .color(color::TEXT_MUTED),
                );
                ui.add_space(theme::SPACE_SM);
                let mut looped = self.project.loop_playback;
                if ui
                    .add_enabled(open, egui::Checkbox::new(&mut looped, "Loop"))
                    .changed()
                {
                    self.project.loop_playback = looped;
                    self.engine.set_loop(looped);
                    self.persist();
                }
            });
        });
    }

    pub(crate) fn tabs(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            if controls::tab(
                ui,
                self.main_view == MainView::Playlist,
                MainView::Playlist.label(),
            )
            .clicked()
            {
                self.switch_view(MainView::Playlist);
            }
            if controls::tab(ui, self.main_view == MainView::Mixer, MainView::Mixer.label())
                .clicked()
            {
                self.switch_view(MainView::Mixer);
            }
            if self.editor.is_some() {
                ui.add_space(theme::SPACE_SM);
                panel::badge(ui, "钢琴卷帘");
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if self.project_path.is_some() {
                    ui.label(
                        RichText::new(format!(
                            "{} 通道 · {} pattern · {} 轨道",
                            self.project.channels.len(),
                            self.project.patterns.len(),
                            self.project.tracks.len()
                        ))
                        .size(theme::FONT_SMALL)
                        .color(color::TEXT_MUTED),
                    );
                }
            });
        });
    }

    pub(crate) fn welcome(&mut self, ui: &mut egui::Ui) {
        ui.vertical_centered(|ui| {
            ui.add_space(72.0);
            egui::Frame::new()
                .fill(color::SURFACE)
                .inner_margin(egui::Margin::same(theme::SPACE_XL as i8))
                .corner_radius(egui::CornerRadius::same(theme::RADIUS_LG))
                .stroke(egui::Stroke::new(1.0, color::BORDER_STRONG))
                .shadow(theme::shadow_modal())
                .show(ui, |ui| {
                    ui.set_width(360.0);
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new("mihray")
                                .size(theme::FONT_TITLE)
                                .strong()
                                .color(color::TEXT),
                        );
                        ui.add_space(theme::SPACE_XS);
                        ui.label(
                            RichText::new("未打开工程")
                                .size(theme::FONT_BODY)
                                .color(color::TEXT_SECONDARY),
                        );
                        ui.add_space(theme::SPACE_LG);
                        if ui
                            .add_sized(
                                [200.0, theme::CONTROL_LARGE],
                                theme::primary_button("新建工程…"),
                            )
                            .clicked()
                        {
                            self.open_new_dialog();
                        }
                        ui.add_space(theme::SPACE_SM);
                        if ui
                            .add_sized(
                                [200.0, theme::CONTROL_LARGE],
                                egui::Button::new("打开工程…"),
                            )
                            .clicked()
                        {
                            self.open_open_dialog();
                        }
                        ui.add_space(theme::SPACE_LG);
                        ui.label(
                            RichText::new("也可以从 File 菜单打开或新建工程")
                                .size(theme::FONT_SMALL)
                                .color(color::TEXT_MUTED),
                        );
                    });
                });
        });
    }
}
