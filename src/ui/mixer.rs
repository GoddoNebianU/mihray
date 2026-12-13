use super::theme;
use super::widgets::{self, channel, panel};
use crate::DawApp;
use eframe::egui;

pub fn show(app: &mut DawApp, ui: &mut egui::Ui) {
    let mut dirty = false;
    let mut commit = false;
    let mut select = None;
    let mut props = None;

    panel::panel_header(ui, "Mixer", |ui| {
        panel::badge(ui, format!("{} 通道", app.project.channels.len()));
    });

    if app.project.channels.is_empty() {
        widgets::empty_state(
            ui,
            "还没有通道",
            Some("在左侧 Channels 或 Channel 菜单中添加"),
        );
        return;
    }

    egui::ScrollArea::horizontal()
        .id_salt("mixer-strips")
        .show(ui, |ui| {
            ui.horizontal_top(|ui| {
                for (index, channel_data) in app.project.channels.iter_mut().enumerate() {
                    let selected = app.selected_channel == Some(index);
                    panel::card_frame(selected, egui::Margin::same(theme::SPACE_SM as i8))
                        .outer_margin(egui::Margin::same(theme::SPACE_XS as i8))
                        .show(ui, |ui| {
                            ui.set_width(channel::MIXER_STRIP_W);
                            ui.vertical(|ui| {
                                let response = channel::channel_title(
                                    ui,
                                    &channel_data.name,
                                    channel_data.midi_channel,
                                    selected,
                                );
                                if response.clicked() {
                                    select = Some(index);
                                }
                                ui.add_space(theme::SPACE_XS);
                                let outcome = channel::channel_strip(
                                    ui,
                                    channel_data,
                                    channel::ChannelLayout::Mixer,
                                );
                                dirty |= outcome.changed;
                                commit |= outcome.commit;
                                ui.add_space(theme::SPACE_XS);
                                if ui
                                    .add_sized(
                                        [channel::MIXER_STRIP_W - 16.0, theme::CONTROL_COMPACT],
                                        egui::Button::new("通道属性…"),
                                    )
                                    .clicked()
                                {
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
    ui.add_space(theme::SPACE_SM);
    widgets::hint(ui, "只调整通道；轨道静音/独奏在播放列表的轨道头。");
}
