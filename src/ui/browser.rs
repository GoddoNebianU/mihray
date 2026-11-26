use super::dialogs::Dialog;
use super::program_select::program_combo;
use crate::DawApp;
use eframe::egui::{self, Button, Color32};
use mihray::project::Articulation;

pub fn show(app: &mut DawApp, ui: &mut egui::Ui) {
    let mut channels_dirty = false;
    let mut channels_commit = false;
    let mut select_channel = None;
    let mut start_rename = None;
    let mut channel_props = None;
    let mut add_channel = false;
    let mut delete_channel = false;
    let mut rename_commit = false;
    let mut rename_cancel = false;

    let mut select_pattern = None;
    let mut open_pattern = None;
    let mut pattern_props = None;
    let mut add_pattern = false;
    let mut delete_pattern = false;
    let mut delete_pattern_id = None;

    let available = ui.available_height();
    ui.horizontal(|ui| {
        ui.heading("Channels");
        if ui.small_button("+").on_hover_text("添加通道").clicked() {
            add_channel = true;
        }
        let can_delete = app.selected_channel.is_some();
        if ui
            .add_enabled(can_delete, Button::new("−").small())
            .on_hover_text("删除选中通道（仅元数据）")
            .clicked()
        {
            delete_channel = true;
        }
    });

    egui::ScrollArea::vertical()
        .id_salt("channel-rack")
        .max_height((available * 0.58).max(150.0))
        .show(ui, |ui| {
            for (index, channel) in app.project.channels.iter_mut().enumerate() {
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if app.renaming_channel == Some(channel.id) {
                            let response = ui.add(
                                egui::TextEdit::singleline(&mut app.rename_buffer)
                                    .id_salt(("rename-channel", channel.id))
                                    .desired_width(150.0),
                            );
                            if !app.rename_needs_focus {
                                app.rename_needs_focus = true;
                                response.request_focus();
                            }
                            if response.lost_focus()
                                || (response.has_focus()
                                    && ui.input(|input| input.key_pressed(egui::Key::Enter)))
                            {
                                rename_commit = true;
                            }
                            if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
                                rename_cancel = true;
                            }
                        } else {
                            let response = ui.selectable_label(
                                app.selected_channel == Some(index),
                                &channel.name,
                            );
                            if response.clicked() {
                                select_channel = Some(index);
                            }
                            if response.double_clicked() {
                                start_rename = Some((channel.id, channel.name.clone()));
                            }
                            response.on_hover_text("单击选中，双击重命名");
                        }
                        ui.label(format!("Ch {}", channel.midi_channel + 1));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("⚙").on_hover_text("通道属性").clicked() {
                                channel_props = Some(index);
                            }
                        });
                    });

                    let channel_id = channel.id;
                    let midi_channel = channel.midi_channel;
                    if program_combo(
                        ui,
                        ("browser-program", channel_id),
                        midi_channel,
                        &mut channel.program,
                    ) {
                        channels_dirty = true;
                        channels_commit = true;
                    }

                    let vol =
                        ui.add(egui::Slider::new(&mut channel.volume, 0.0..=1.0).text("Vol"));
                    if vol.changed() {
                        channels_dirty = true;
                        if !vol.dragged() {
                            channels_commit = true;
                        }
                    }
                    if vol.drag_stopped() {
                        channels_commit = true;
                    }
                    let pan = ui.add(egui::Slider::new(&mut channel.pan, -1.0..=1.0).text("Pan"));
                    if pan.changed() {
                        channels_dirty = true;
                        if !pan.dragged() {
                            channels_commit = true;
                        }
                    }
                    if pan.drag_stopped() {
                        channels_commit = true;
                    }
                    ui.horizontal(|ui| {
                        if ui.checkbox(&mut channel.muted, "Mute").changed() {
                            channels_dirty = true;
                            channels_commit = true;
                        }
                        if ui.checkbox(&mut channel.solo, "Solo").changed() {
                            channels_dirty = true;
                            channels_commit = true;
                        }
                        let mut articulation = channel.articulation;
                        egui::ComboBox::from_id_salt(("browser-art", channel.id))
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
                            channels_dirty = true;
                            channels_commit = true;
                        }
                    });
                });
            }
        });

    if let Some((id, name)) = start_rename {
        app.renaming_channel = Some(id);
        app.rename_buffer = name;
        app.rename_needs_focus = false;
    }
    if rename_cancel {
        app.renaming_channel = None;
        app.rename_buffer.clear();
        app.rename_needs_focus = false;
    } else if rename_commit {
        commit_channel_rename(app);
    }
    if let Some(index) = select_channel {
        app.select_channel(index);
    }
    if let Some(index) = channel_props {
        app.open_channel_dialog(index);
    }
    if add_channel {
        app.add_channel();
    }
    if delete_channel {
        if let Some(index) = app.selected_channel {
            if let Some(channel) = app.project.channels.get(index) {
                app.dialog = Some(Dialog::ConfirmDeleteChannel {
                    id: channel.id,
                    name: channel.name.clone(),
                });
            }
        }
    }

    ui.separator();
    ui.horizontal(|ui| {
        ui.heading("Patterns");
        if ui.small_button("+").on_hover_text("添加 pattern").clicked() {
            add_pattern = true;
        }
        let can_delete = app.selected_pattern.is_some();
        if ui
            .add_enabled(can_delete, Button::new("−").small())
            .on_hover_text("删除选中 pattern")
            .clicked()
        {
            delete_pattern = true;
        }
    });

    ui.label(
        egui::RichText::new(
            "单击设为播放列表画笔，双击打开钢琴卷帘；在空轨道单击放置 clip；删除 Pattern 会同时移除引用它的 clip。",
        )
        .small()
        .color(Color32::from_gray(140)),
    );

    egui::ScrollArea::vertical()
        .id_salt("pattern-picker")
        .show(ui, |ui| {
            for pattern in &app.project.patterns {
                let selected = app.selected_pattern == Some(pattern.id);
                let note_count = app
                    .patterns
                    .get(&pattern.id)
                    .map(|parsed| parsed.notes.len())
                    .unwrap_or(0);
                let response = ui.horizontal(|ui| {
                    let response = ui.selectable_label(selected, &pattern.name);
                    ui.label(format!("{note_count} 音符"));
                    response
                });
                let response = response.inner;
                if response.clicked() {
                    select_pattern = Some(pattern.id);
                }
                if response.double_clicked() {
                    open_pattern = Some(pattern.id);
                }
                response.context_menu(|ui| {
                    if ui.button("打开钢琴卷帘").clicked() {
                        open_pattern = Some(pattern.id);
                        ui.close();
                    }
                    if ui.button("Pattern 属性…").clicked() {
                        pattern_props = Some(pattern.id);
                        ui.close();
                    }
                    if ui.button("删除 Pattern").clicked() {
                        delete_pattern_id = Some(pattern.id);
                        ui.close();
                    }
                });
                response.on_hover_text("单击设为画笔，双击打开钢琴卷帘");
            }
        });

    if let Some(id) = select_pattern {
        app.selected_pattern = Some(id);
    }
    if let Some(id) = open_pattern {
        app.open_editor(id);
    }
    if let Some(id) = pattern_props {
        app.open_pattern_dialog_by_id(id);
    }
    if add_pattern {
        if let Err(error) = app.add_pattern() {
            app.error = Some(error);
        }
    }
    let delete_target =
        delete_pattern_id.or(delete_pattern.then_some(app.selected_pattern).flatten());
    if let Some(id) = delete_target {
        if let Some(pattern) = app.project.patterns.iter().find(|pattern| pattern.id == id) {
            app.dialog = Some(Dialog::ConfirmDeletePattern {
                id,
                name: pattern.name.clone(),
            });
        }
    }

    if channels_dirty {
        app.sync_editor_channels();
        app.apply_schedule();
    }
    if channels_commit {
        app.persist();
    }
}

fn commit_channel_rename(app: &mut DawApp) {
    let Some(id) = app.renaming_channel.take() else {
        return;
    };
    app.rename_needs_focus = false;
    let name = app.rename_buffer.trim().to_owned();
    if name.is_empty() {
        app.error = Some("通道名称不能为空".to_owned());
        return;
    }
    if app
        .project
        .channels
        .iter()
        .any(|channel| channel.id != id && channel.name == name)
    {
        app.error = Some("通道名称已存在".to_owned());
        return;
    }
    if let Some(channel) = app
        .project
        .channels
        .iter_mut()
        .find(|channel| channel.id == id)
    {
        channel.name = name;
    }
    app.sync_editor_channels();
    app.persist();
}
