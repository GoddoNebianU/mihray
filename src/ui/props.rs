use super::program_select::program_combo;
use super::theme::{self, color};
use super::widgets::controls::{self, FooterAction};
use super::widgets::{self, panel};
use eframe::egui::{self, RichText};
use mihray::project::{clamp_program_for_channel, Articulation, Channel, Pattern};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PropsResult {
    Open,
    Apply,
    Cancel,
}

pub struct ChannelDialog {
    pub index: usize,
    pub draft: Channel,
    pub error: Option<String>,
}

impl ChannelDialog {
    pub fn new(index: usize, channel: &Channel) -> Self {
        Self {
            index,
            draft: channel.clone(),
            error: None,
        }
    }
}

pub struct PatternDialog {
    pub index: usize,
    pub name: String,
    pub file: String,
    pub error: Option<String>,
}

impl PatternDialog {
    pub fn new(index: usize, pattern: &Pattern) -> Self {
        Self {
            index,
            name: pattern.name.clone(),
            file: pattern.file.clone(),
            error: None,
        }
    }
}

pub struct TrackDialog {
    pub index: usize,
    pub name: String,
    pub linked: Option<u32>,
    pub muted: bool,
    pub solo: bool,
    pub error: Option<String>,
}

pub struct ClipDialog {
    pub track: usize,
    pub clip: usize,
    pub pattern: u32,
    pub start: f64,
    pub length: Option<f64>,
    pub offset: f64,
    pub muted: bool,
    pub error: Option<String>,
}

fn error_label(ui: &mut egui::Ui, error: &Option<String>) {
    if let Some(error) = error {
        widgets::feedback::error_banner(ui, error);
    }
}

fn finish(ui: &mut egui::Ui, error: &Option<String>, result: &mut PropsResult) {
    if error.is_some() {
        ui.add_space(theme::SPACE_SM);
        error_label(ui, error);
    }
    if let Some(action) = controls::dialog_footer(ui, "应用", false) {
        *result = match action {
            FooterAction::Cancel => PropsResult::Cancel,
            FooterAction::Confirm => PropsResult::Apply,
        };
    }
}


pub fn channel_window(ctx: &egui::Context, dialog: &mut ChannelDialog) -> PropsResult {
    let mut open = true;
    let mut result = PropsResult::Open;
    egui::Window::new("通道属性")
        .id(egui::Id::new(("channel-props", dialog.index)))
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .frame(theme::frame_modal())
        .default_width(theme::PROPERTY_WIDTH)
        .show(ctx, |ui| {
            ui.set_width(theme::PROPERTY_WIDTH);
            panel::form_grid(ui, "channel-props-grid", |ui| {
                panel::field_label(ui, "名称");
                ui.add(
                    egui::TextEdit::singleline(&mut dialog.draft.name)
                        .desired_width(f32::INFINITY),
                );
                ui.end_row();

                panel::field_label(ui, "MIDI 通道");
                let previous = dialog.draft.midi_channel;
                egui::ComboBox::from_id_salt("channel-props-midi")
                    .selected_text(format!("Ch {}", dialog.draft.midi_channel + 1))
                    .width(120.0)
                    .show_ui(ui, |ui| {
                        for channel in 0..16u8 {
                            ui.selectable_value(
                                &mut dialog.draft.midi_channel,
                                channel,
                                format!("Ch {}", channel + 1),
                            );
                        }
                    });
                if dialog.draft.midi_channel != previous {
                    dialog.draft.program =
                        clamp_program_for_channel(dialog.draft.midi_channel, dialog.draft.program);
                }
                ui.end_row();

                panel::field_label(ui, "音色");
                program_combo(
                    ui,
                    ("channel-props-program", dialog.index),
                    dialog.draft.midi_channel,
                    &mut dialog.draft.program,
                );
                ui.end_row();

                panel::field_label(ui, "音量");
                ui.add(
                    egui::Slider::new(&mut dialog.draft.volume, 0.0..=1.0).show_value(true),
                );
                ui.end_row();

                panel::field_label(ui, "声像");
                ui.add(egui::Slider::new(&mut dialog.draft.pan, -1.0..=1.0).show_value(true));
                ui.end_row();

                panel::field_label(ui, "发音法");
                egui::ComboBox::from_id_salt("channel-props-art")
                    .selected_text(dialog.draft.articulation.label())
                    .width(140.0)
                    .show_ui(ui, |ui| {
                        for articulation in Articulation::ALL {
                            ui.selectable_value(
                                &mut dialog.draft.articulation,
                                articulation,
                                articulation.label(),
                            );
                        }
                    });
                ui.end_row();

                panel::field_label(ui, "状态");
                ui.horizontal(|ui| {
                    ui.checkbox(&mut dialog.draft.muted, "静音");
                    ui.checkbox(&mut dialog.draft.solo, "独奏");
                });
                ui.end_row();
            });
            finish(ui, &dialog.error, &mut result);
        });
    if !open {
        return PropsResult::Cancel;
    }
    result
}

pub fn pattern_window(ctx: &egui::Context, dialog: &mut PatternDialog) -> PropsResult {
    let mut open = true;
    let mut result = PropsResult::Open;
    egui::Window::new("Pattern 属性")
        .id(egui::Id::new(("pattern-props", dialog.index)))
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .frame(theme::frame_modal())
        .default_width(theme::DIALOG_WIDTH)
        .show(ctx, |ui| {
            ui.set_width(theme::DIALOG_WIDTH);
            panel::form_grid(ui, "pattern-props-grid", |ui| {
                panel::field_label(ui, "名称");
                ui.add(egui::TextEdit::singleline(&mut dialog.name).desired_width(f32::INFINITY));
                ui.end_row();
                panel::field_label(ui, "MIDI 文件");
                ui.add(egui::TextEdit::singleline(&mut dialog.file).desired_width(f32::INFINITY));
                ui.end_row();
            });
            ui.add_space(theme::SPACE_XS);
            super::widgets::hint(ui, "相对路径按工程目录解析；修改文件会重新加载音符。");
            finish(ui, &dialog.error, &mut result);
        });
    if !open {
        return PropsResult::Cancel;
    }
    result
}

pub fn track_window(
    ctx: &egui::Context,
    dialog: &mut TrackDialog,
    channels: &[Channel],
) -> PropsResult {
    let mut open = true;
    let mut result = PropsResult::Open;
    egui::Window::new("轨道属性")
        .id(egui::Id::new(("track-props", dialog.index)))
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .frame(theme::frame_modal())
        .default_width(theme::PROPERTY_WIDTH)
        .show(ctx, |ui| {
            ui.set_width(theme::PROPERTY_WIDTH);
            panel::form_grid(ui, "track-props-grid", |ui| {
                panel::field_label(ui, "名称");
                ui.add(egui::TextEdit::singleline(&mut dialog.name).desired_width(f32::INFINITY));
                ui.end_row();

                panel::field_label(ui, "链接通道");
                let label = dialog
                    .linked
                    .and_then(|id| channels.iter().find(|channel| channel.id == id))
                    .map(|channel| channel.name.clone())
                    .unwrap_or_else(|| "无".to_owned());
                egui::ComboBox::from_id_salt("track-props-linked")
                    .selected_text(label)
                    .width(160.0)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut dialog.linked, None, "无");
                        for channel in channels {
                            ui.selectable_value(
                                &mut dialog.linked,
                                Some(channel.id),
                                &channel.name,
                            );
                        }
                    });
                ui.end_row();

                panel::field_label(ui, "状态");
                ui.horizontal(|ui| {
                    ui.checkbox(&mut dialog.muted, "静音");
                    ui.checkbox(&mut dialog.solo, "独奏");
                });
                ui.end_row();
            });
            finish(ui, &dialog.error, &mut result);
        });
    if !open {
        return PropsResult::Cancel;
    }
    result
}

pub fn clip_window(
    ctx: &egui::Context,
    dialog: &mut ClipDialog,
    patterns: &[Pattern],
) -> PropsResult {
    let mut open = true;
    let mut result = PropsResult::Open;
    let pattern_label = patterns
        .iter()
        .find(|pattern| pattern.id == dialog.pattern)
        .map(|pattern| pattern.name.clone())
        .unwrap_or_else(|| format!("pattern {}", dialog.pattern));
    egui::Window::new("Clip 属性")
        .id(egui::Id::new(("clip-props", dialog.track, dialog.clip)))
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .frame(theme::frame_modal())
        .default_width(theme::PROPERTY_WIDTH)
        .show(ctx, |ui| {
            ui.set_width(theme::PROPERTY_WIDTH);
            panel::form_grid(ui, "clip-props-grid", |ui| {
                panel::field_label(ui, "Pattern");
                egui::ComboBox::from_id_salt("clip-props-pattern")
                    .selected_text(pattern_label)
                    .width(180.0)
                    .show_ui(ui, |ui| {
                        for pattern in patterns {
                            ui.selectable_value(&mut dialog.pattern, pattern.id, &pattern.name);
                        }
                    });
                ui.end_row();

                panel::field_label(ui, "起始拍");
                ui.add(
                    egui::DragValue::new(&mut dialog.start)
                        .range(0.0..=100_000.0)
                        .speed(0.25),
                );
                ui.end_row();

                panel::field_label(ui, "长度");
                let mut auto = dialog.length.is_none();
                ui.horizontal(|ui| {
                    if ui.checkbox(&mut auto, "自动").changed() {
                        dialog.length = if auto { None } else { Some(4.0) };
                    }
                    if let Some(length) = dialog.length.as_mut() {
                        ui.add(
                            egui::DragValue::new(length)
                                .range(0.01..=100_000.0)
                                .speed(0.25),
                        );
                    } else {
                        ui.label(
                            RichText::new("到 pattern 末尾")
                                .size(theme::FONT_SMALL)
                                .color(color::TEXT_MUTED),
                        );
                    }
                });
                ui.end_row();

                panel::field_label(ui, "偏移");
                ui.add(
                    egui::DragValue::new(&mut dialog.offset)
                        .range(0.0..=100_000.0)
                        .speed(0.25),
                );
                ui.end_row();

                panel::field_label(ui, "状态");
                ui.checkbox(&mut dialog.muted, "静音");
                ui.end_row();
            });
            finish(ui, &dialog.error, &mut result);
        });
    if !open {
        return PropsResult::Cancel;
    }
    result
}
