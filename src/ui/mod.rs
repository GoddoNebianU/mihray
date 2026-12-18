pub mod app_actions;
pub mod browser;
pub mod dialog_openers;
pub mod dialogs;
pub mod editor_host;
pub mod history;
pub mod lifecycle;
pub mod menubar;
pub mod mixer;
pub mod playlist;
pub mod playlist_edit;
pub mod playlist_geometry;
pub mod playlist_interact;
pub mod playlist_model;
pub mod playlist_nav;
pub mod playlist_paint;
pub mod playlist_scroll;
pub mod program_select;
pub mod project_io;
pub mod props;
pub mod props_apply;
pub mod shell;
pub mod theme;
pub mod undo;
pub mod watch;
pub mod widgets;

use crate::DawApp;
use eframe::egui::{self, Align, Layout, RichText};
use mihray::project::Project;
use theme::color;
use widgets::feedback::export_tone;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MainView {
    Playlist,
    Mixer,
}

impl MainView {
    pub fn label(self) -> &'static str {
        match self {
            MainView::Playlist => "播放列表",
            MainView::Mixer => "Mixer",
        }
    }
}

pub fn clip_color(
    project: &Project,
    linked_channel: Option<u32>,
    pattern_id: u32,
) -> egui::Color32 {
    let track_colors = color::TRACK_COLORS;
    let index = linked_channel
        .and_then(|id| project.channels.iter().position(|channel| channel.id == id))
        .unwrap_or(pattern_id as usize);
    track_colors[index % track_colors.len()]
}

pub fn status_bar(app: &mut DawApp, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        if let Some(error) = app.error.as_deref() {
            let dismiss = ui.small_button("×").on_hover_text("关闭提示").clicked();
            if ui
                .small_button("复制")
                .on_hover_text("复制完整错误信息")
                .clicked()
            {
                ui.ctx().copy_text(error.to_owned());
            }
            ui.add(
                egui::Label::new(
                    RichText::new(format!("⚠ {error}"))
                        .size(theme::FONT_SMALL)
                        .color(color::ERROR),
                )
                .truncate(),
            )
            .on_hover_text(error);
            if dismiss {
                app.error = None;
            }
            return;
        }
        let path = app
            .project_path
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| "未打开工程".to_owned());
        ui.add(
            egui::Label::new(
                RichText::new(path)
                    .size(theme::FONT_SMALL)
                    .color(color::TEXT_MUTED),
            )
            .truncate(),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if let Some(status) = &app.export_status {
                widgets::feedback::tone_chip(
                    ui,
                    status,
                    export_tone(app.export_failed, app.export_job.is_some()),
                );
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use mihray::project::Channel;

    #[test]
    fn clip_color_prefers_linked_channel() {
        let project = Project {
            channels: vec![
                Channel {
                    id: 7,
                    ..Channel::default()
                },
                Channel {
                    id: 9,
                    ..Channel::default()
                },
            ],
            ..Project::default()
        };
        let colors = color::TRACK_COLORS;
        assert_eq!(clip_color(&project, Some(9), 0), colors[1 % colors.len()]);
        assert_eq!(clip_color(&project, Some(404), 3), colors[3 % colors.len()]);
        assert_eq!(clip_color(&project, None, 0), colors[0]);
    }

    #[test]
    fn main_view_labels_are_stable() {
        assert_eq!(MainView::Playlist.label(), "播放列表");
        assert_eq!(MainView::Mixer.label(), "Mixer");
    }
}
