use super::props::{self, ChannelDialog, ClipDialog, PatternDialog, PropsResult, TrackDialog};
use crate::DawApp;
use eframe::egui::{self, Color32, Id};
use mihray::project;
use mihray::render::AudioFormat;
use std::path::PathBuf;

pub struct PathState {
    pub path: String,
    pub overwrite: bool,
    pub error: Option<String>,
    pub focus_requested: bool,
}

impl PathState {
    pub fn new(path: String, overwrite: bool) -> Self {
        Self {
            path,
            overwrite,
            error: None,
            focus_requested: false,
        }
    }
}

pub struct SettingsState {
    pub key: String,
    pub soundfont: String,
    pub error: Option<String>,
}

pub struct ExportState {
    pub path: String,
    pub format: AudioFormat,
}

pub enum Dialog {
    New(PathState),
    Open(PathState),
    SaveAs(PathState),
    Settings(SettingsState),
    Export(ExportState),
    ConfirmDeleteChannel { id: u32, name: String },
    ConfirmDeletePattern { id: u32, name: String },
    Channel(ChannelDialog),
    Pattern(PatternDialog),
    Track(TrackDialog),
    Clip(ClipDialog),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ModalAction {
    Open,
    Cancel,
    Confirm,
}

fn error_label(ui: &mut egui::Ui, error: &Option<String>) {
    if let Some(error) = error {
        ui.colored_label(Color32::from_rgb(235, 100, 100), error);
    }
}

fn path_modal(
    ctx: &egui::Context,
    title: &str,
    label: &str,
    state: &mut PathState,
    allow_overwrite: bool,
) -> ModalAction {
    let mut action = ModalAction::Open;
    let modal = egui::Modal::new(Id::new(("path-modal", title))).show(ctx, |ui| {
        ui.set_width(440.0);
        ui.heading(title);
        ui.label(label);
        let response =
            ui.add(egui::TextEdit::singleline(&mut state.path).desired_width(f32::INFINITY));
        if !state.focus_requested {
            state.focus_requested = true;
            response.request_focus();
        }
        if allow_overwrite {
            ui.checkbox(&mut state.overwrite, "覆盖已存在的工程文件");
        }
        error_label(ui, &state.error);
        ui.horizontal(|ui| {
            if ui.button("取消").clicked() {
                action = ModalAction::Cancel;
            }
            if ui.button("确定").clicked() {
                action = ModalAction::Confirm;
            }
        });
    });
    if modal.backdrop_response.clicked() && matches!(action, ModalAction::Open) {
        action = ModalAction::Cancel;
    }
    action
}

fn confirm_modal(ctx: &egui::Context, title: &str, message: &str) -> ModalAction {
    let mut action = ModalAction::Open;
    let modal = egui::Modal::new(Id::new(("confirm-modal", title))).show(ctx, |ui| {
        ui.set_width(420.0);
        ui.heading(title);
        ui.label(message);
        ui.horizontal(|ui| {
            if ui.button("取消").clicked() {
                action = ModalAction::Cancel;
            }
            if ui
                .add(egui::Button::new("确定").fill(Color32::from_rgb(150, 60, 60)))
                .clicked()
            {
                action = ModalAction::Confirm;
            }
        });
    });
    if modal.backdrop_response.clicked() && matches!(action, ModalAction::Open) {
        action = ModalAction::Cancel;
    }
    action
}

pub fn show(app: &mut DawApp, ctx: &egui::Context) {
    let Some(dialog) = app.dialog.take() else {
        return;
    };
    match dialog {
        Dialog::New(mut state) => {
            match path_modal(ctx, "新建工程", "工程文件路径", &mut state, true) {
                ModalAction::Open => app.dialog = Some(Dialog::New(state)),
                ModalAction::Cancel => {}
                ModalAction::Confirm => {
                    match app.new_project(PathBuf::from(state.path.trim()), state.overwrite) {
                        Ok(()) => {}
                        Err(error) => {
                            state.error = Some(error);
                            app.dialog = Some(Dialog::New(state));
                        }
                    }
                }
            }
        }
        Dialog::Open(mut state) => {
            match path_modal(ctx, "打开工程", "工程文件路径", &mut state, false) {
                ModalAction::Open => app.dialog = Some(Dialog::Open(state)),
                ModalAction::Cancel => {}
                ModalAction::Confirm => {
                    match app.open_project_path(PathBuf::from(state.path.trim())) {
                        Ok(()) => {}
                        Err(error) => {
                            state.error = Some(error);
                            app.dialog = Some(Dialog::Open(state));
                        }
                    }
                }
            }
        }
        Dialog::SaveAs(mut state) => {
            match path_modal(ctx, "另存为", "新工程文件路径", &mut state, false) {
                ModalAction::Open => app.dialog = Some(Dialog::SaveAs(state)),
                ModalAction::Cancel => {}
                ModalAction::Confirm => {
                    match app.save_project_as(PathBuf::from(state.path.trim())) {
                        Ok(()) => {}
                        Err(error) => {
                            state.error = Some(error);
                            app.dialog = Some(Dialog::SaveAs(state));
                        }
                    }
                }
            }
        }
        Dialog::Settings(mut state) => {
            let mut action = ModalAction::Open;
            let modal = egui::Modal::new(Id::new("project-settings")).show(ctx, |ui| {
                ui.set_width(460.0);
                ui.heading("工程设置");
                egui::Grid::new("settings-grid")
                    .num_columns(2)
                    .spacing([12.0, 8.0])
                    .show(ui, |ui| {
                        ui.label("调号");
                        egui::ComboBox::from_id_salt("settings-key")
                            .selected_text(state.key.clone())
                            .show_ui(ui, |ui| {
                                for key in project::KEY_SIGNATURES {
                                    ui.selectable_value(&mut state.key, key.to_owned(), key);
                                }
                            });
                        ui.end_row();

                        ui.label("SoundFont");
                        ui.add(
                            egui::TextEdit::singleline(&mut state.soundfont)
                                .desired_width(f32::INFINITY),
                        );
                        ui.end_row();
                    });
                error_label(ui, &state.error);
                ui.horizontal(|ui| {
                    if ui.button("取消").clicked() {
                        action = ModalAction::Cancel;
                    }
                    if ui.button("应用").clicked() {
                        action = ModalAction::Confirm;
                    }
                });
            });
            if modal.backdrop_response.clicked() && matches!(action, ModalAction::Open) {
                action = ModalAction::Cancel;
            }
            match action {
                ModalAction::Open => app.dialog = Some(Dialog::Settings(state)),
                ModalAction::Cancel => {}
                ModalAction::Confirm => {
                    match app.apply_project_settings(&state.key, &state.soundfont) {
                        Ok(()) => {}
                        Err(error) => {
                            state.error = Some(error);
                            app.dialog = Some(Dialog::Settings(state));
                        }
                    }
                }
            }
        }
        Dialog::Export(mut state) => {
            let mut action = ModalAction::Open;
            let modal = egui::Modal::new(Id::new("export-audio")).show(ctx, |ui| {
                ui.set_width(460.0);
                ui.heading("导出音频");
                egui::Grid::new("export-grid")
                    .num_columns(2)
                    .spacing([12.0, 8.0])
                    .show(ui, |ui| {
                        ui.label("输出文件");
                        ui.add(
                            egui::TextEdit::singleline(&mut state.path)
                                .desired_width(f32::INFINITY),
                        );
                        ui.end_row();
                        ui.label("格式");
                        egui::ComboBox::from_id_salt("export-dialog-format")
                            .selected_text(state.format.label())
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut state.format, AudioFormat::Wav, "WAV");
                                ui.selectable_value(&mut state.format, AudioFormat::Mp3, "MP3");
                            });
                        ui.end_row();
                    });
                ui.label("相对路径按工程目录解析；MP3 需要系统 ffmpeg。");
                ui.horizontal(|ui| {
                    if ui.button("取消").clicked() {
                        action = ModalAction::Cancel;
                    }
                    if ui.button("开始导出").clicked() {
                        action = ModalAction::Confirm;
                    }
                });
            });
            if modal.backdrop_response.clicked() && matches!(action, ModalAction::Open) {
                action = ModalAction::Cancel;
            }
            match action {
                ModalAction::Open => app.dialog = Some(Dialog::Export(state)),
                ModalAction::Cancel => {}
                ModalAction::Confirm => {
                    app.export_path = state.path;
                    app.export_format = state.format;
                    app.start_export();
                }
            }
        }
        Dialog::ConfirmDeleteChannel { id, name } => {
            let message = format!(
                "删除通道「{name}」只移除工程元数据；pattern 中的音符仍保留在 .mid 文件里。"
            );
            match confirm_modal(ctx, "删除通道", &message) {
                ModalAction::Open => {
                    app.dialog = Some(Dialog::ConfirmDeleteChannel { id, name });
                }
                ModalAction::Cancel => {}
                ModalAction::Confirm => app.delete_channel_by_id(id),
            }
        }
        Dialog::ConfirmDeletePattern { id, name } => {
            let message = format!(
                "删除 pattern「{name}」会同时移除时间线上引用它的 clip；.mid 文件保留在磁盘上。"
            );
            match confirm_modal(ctx, "删除 Pattern", &message) {
                ModalAction::Open => {
                    app.dialog = Some(Dialog::ConfirmDeletePattern { id, name });
                }
                ModalAction::Cancel => {}
                ModalAction::Confirm => app.delete_pattern_by_id(id),
            }
        }
        Dialog::Channel(mut dialog) => match props::channel_window(ctx, &mut dialog) {
            PropsResult::Open => app.dialog = Some(Dialog::Channel(dialog)),
            PropsResult::Cancel => {}
            PropsResult::Apply => match app.apply_channel_dialog(&dialog) {
                Ok(()) => {}
                Err(error) => {
                    dialog.error = Some(error);
                    app.dialog = Some(Dialog::Channel(dialog));
                }
            },
        },
        Dialog::Pattern(mut dialog) => match props::pattern_window(ctx, &mut dialog) {
            PropsResult::Open => app.dialog = Some(Dialog::Pattern(dialog)),
            PropsResult::Cancel => {}
            PropsResult::Apply => match app.apply_pattern_dialog(&dialog) {
                Ok(()) => {}
                Err(error) => {
                    dialog.error = Some(error);
                    app.dialog = Some(Dialog::Pattern(dialog));
                }
            },
        },
        Dialog::Track(mut dialog) => {
            match props::track_window(ctx, &mut dialog, &app.project.channels) {
                PropsResult::Open => app.dialog = Some(Dialog::Track(dialog)),
                PropsResult::Cancel => {}
                PropsResult::Apply => match app.apply_track_dialog(&dialog) {
                    Ok(()) => {}
                    Err(error) => {
                        dialog.error = Some(error);
                        app.dialog = Some(Dialog::Track(dialog));
                    }
                },
            }
        }
        Dialog::Clip(mut dialog) => {
            match props::clip_window(ctx, &mut dialog, &app.project.patterns) {
                PropsResult::Open => app.dialog = Some(Dialog::Clip(dialog)),
                PropsResult::Cancel => {}
                PropsResult::Apply => match app.apply_clip_dialog(&dialog) {
                    Ok(()) => {}
                    Err(error) => {
                        dialog.error = Some(error);
                        app.dialog = Some(Dialog::Clip(dialog));
                    }
                },
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn confirm_modal_defaults_to_open() {
        let ctx = egui::Context::default();
        let mut out = None;
        // egui 0.35 exposes `run_ui` (the old `Context::run` is private).
        let _ = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1280.0, 720.0),
                )),
                ..Default::default()
            },
            |ui| {
                out = Some(confirm_modal(ui.ctx(), "t", "m"));
            },
        );
        assert_eq!(out, Some(ModalAction::Open));
    }
}
