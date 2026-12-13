use super::dialogs::Dialog;
use super::theme;
use super::widgets::{self, channel, controls, panel};
use crate::DawApp;
use eframe::egui::{self, RichText};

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
    panel::panel_header(ui, "通道", |ui| {
        if controls::icon_button(ui, "−", "删除选中通道（仅元数据）")
            .clicked()
            && app.selected_channel.is_some()
        {
            delete_channel = true;
        }
        if controls::icon_button(ui, "+", "添加通道").clicked() {
            add_channel = true;
        }
    });

    egui::ScrollArea::vertical()
        .id_salt("channel-rack")
        .max_height((available - 170.0).max(150.0))
        .show(ui, |ui| {
            if app.project.channels.is_empty() {
                widgets::empty_state(ui, "还没有通道", Some("点击 + 添加一个乐器通道"));
            }
            for (index, channel_data) in app.project.channels.iter_mut().enumerate() {
                let selected = app.selected_channel == Some(index);
                panel::card_frame(selected, egui::Margin::symmetric(8, 6))
                    .outer_margin(egui::Margin::symmetric(0, 2))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            if app.renaming_channel == Some(channel_data.id) {
                                let response = ui.add(
                                    egui::TextEdit::singleline(&mut app.rename_buffer)
                                        .id_salt(("rename-channel", channel_data.id))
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
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        panel::badge(
                                            ui,
                                            format!("Ch {}", channel_data.midi_channel + 1),
                                        );
                                    },
                                );
                            } else {
                                let name_width =
                                    (ui.available_width() - 84.0).max(60.0);
                                let shown = panel::elide(
                                    &channel_data.name,
                                    name_width,
                                    theme::FONT_BODY,
                                );
                                let response = ui
                                    .selectable_label(
                                        selected,
                                        RichText::new(shown)
                                            .size(theme::FONT_BODY)
                                            .strong(),
                                    )
                                    .on_hover_text(format!(
                                        "{}\n单击选中，双击重命名",
                                        channel_data.name
                                    ));
                                if response.clicked() {
                                    select_channel = Some(index);
                                }
                                if response.double_clicked() {
                                    start_rename =
                                        Some((channel_data.id, channel_data.name.clone()));
                                }

                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if controls::icon_button(ui, "⚙", "通道属性").clicked() {
                                            channel_props = Some(index);
                                        }
                                        panel::badge(
                                            ui,
                                            format!("Ch {}", channel_data.midi_channel + 1),
                                        );
                                    },
                                );
                            }
                        });

                        let outcome = channel::channel_strip(
                            ui,
                            channel_data,
                            channel::ChannelLayout::Rack,
                        );
                        channels_dirty |= outcome.changed;
                        channels_commit |= outcome.commit;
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

    ui.add_space(theme::SPACE_SM);
    panel::panel_header(ui, "Patterns", |ui| {
        if controls::icon_button(ui, "−", "删除选中 pattern").clicked()
            && app.selected_pattern.is_some()
        {
            delete_pattern = true;
        }
        if controls::icon_button(ui, "+", "添加 pattern").clicked() {
            add_pattern = true;
        }
    });
    widgets::hint(ui, "单击画笔 · 双击卷帘 · 删除会移除 clip");
    ui.add_space(theme::SPACE_XS);

    egui::ScrollArea::vertical()
        .id_salt("pattern-picker")
        .show(ui, |ui| {
            if app.project.patterns.is_empty() {
                widgets::empty_state(ui, "还没有 pattern", Some("点击 + 新建一个 MIDI pattern"));
            }
            for pattern in &app.project.patterns {
                let selected = app.selected_pattern == Some(pattern.id);
                let note_count = app
                    .patterns
                    .get(&pattern.id)
                    .map(|parsed| parsed.notes.len())
                    .unwrap_or(0);
                let response = ui
                    .horizontal(|ui| {
                        let name_width = (ui.available_width() - 92.0).max(60.0);
                        let shown =
                            panel::elide(&pattern.name, name_width, theme::FONT_BODY);
                        let response = ui
                            .selectable_label(
                                selected,
                                RichText::new(shown).size(theme::FONT_BODY),
                            )
                            .on_hover_text(format!(
                                "{}\n单击设为画笔，双击打开钢琴卷帘",
                                pattern.name
                            ));
                        ui.with_layout(
                            egui::Layout::right_to_left(egui::Align::Center),
                            |ui| panel::badge(ui, format!("{note_count} 音符")),
                        );
                        response
                    })
                    .inner;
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
