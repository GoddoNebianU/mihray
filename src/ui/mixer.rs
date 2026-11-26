use super::program_select::program_combo;
use crate::DawApp;
use eframe::egui::{self, Color32};
use mihray::project::Articulation;

pub fn show(app: &mut DawApp, ui: &mut egui::Ui) {
    let mut dirty = false;
    let mut commit = false;
    let mut select = None;
    let mut props = None;

    if app.project.channels.is_empty() {
        ui.centered_and_justified(|ui| {
            ui.label("还没有通道；在左侧 Channels 或 Channel 菜单中添加。");
        });
        return;
    }

    egui::ScrollArea::horizontal()
        .id_salt("mixer-strips")
        .show(ui, |ui| {
            ui.horizontal_top(|ui| {
                for (index, channel) in app.project.channels.iter_mut().enumerate() {
                    egui::Frame::group(ui.style()).show(ui, |ui| {
                        ui.set_width(170.0);
                        ui.vertical(|ui| {
                            if ui
                                .selectable_label(
                                    app.selected_channel == Some(index),
                                    &channel.name,
                                )
                                .clicked()
                            {
                                select = Some(index);
                            }
                            ui.label(format!("Ch {}", channel.midi_channel + 1));
                            let channel_id = channel.id;
                            let midi_channel = channel.midi_channel;
                            if program_combo(
                                ui,
                                ("mixer-program", channel_id),
                                midi_channel,
                                &mut channel.program,
                            ) {
                                dirty = true;
                                commit = true;
                            }

                            let vol =
                                ui.add(egui::Slider::new(&mut channel.volume, 0.0..=1.0).text("Vol"));
                            if vol.changed() {
                                dirty = true;
                                if !vol.dragged() {
                                    commit = true;
                                }
                            }
                            if vol.drag_stopped() {
                                commit = true;
                            }
                            let pan =
                                ui.add(egui::Slider::new(&mut channel.pan, -1.0..=1.0).text("Pan"));
                            if pan.changed() {
                                dirty = true;
                                if !pan.dragged() {
                                    commit = true;
                                }
                            }
                            if pan.drag_stopped() {
                                commit = true;
                            }
                            ui.horizontal(|ui| {
                                if ui.checkbox(&mut channel.muted, "Mute").changed() {
                                    dirty = true;
                                    commit = true;
                                }
                                if ui.checkbox(&mut channel.solo, "Solo").changed() {
                                    dirty = true;
                                    commit = true;
                                }
                            });
                            let mut articulation = channel.articulation;
                            egui::ComboBox::from_id_salt(("mixer-art", channel.id))
                                .selected_text(articulation.label())
                                .show_ui(ui, |ui| {
                                    for candidate in Articulation::ALL {
                                        ui.selectable_value(
                                            &mut articulation,
                                            candidate,
                                            candidate.label(),
                                        );
                                    }
                                });
                            if articulation != channel.articulation {
                                channel.articulation = articulation;
                                dirty = true;
                                commit = true;
                            }
                            if ui.small_button("通道属性…").clicked() {
                                props = Some(index);
                            }
                        });
                    });
                }
            });
        });

    if let Some(index) = select {
        app.select_channel(index);
    }
    if let Some(index) = props {
        app.open_channel_dialog(index);
    }
    if dirty {
        app.sync_editor_channels();
        app.apply_schedule();
    }
    if commit {
        app.persist();
    }
    ui.separator();
    ui.label(
        egui::RichText::new("混音器只调整通道；轨道静音/独奏在播放列表的轨道头。")
            .color(Color32::from_gray(140)),
    );
}
