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
pub mod project_io;
pub mod program_select;
pub mod props;
pub mod props_apply;
pub mod shell;
pub mod undo;
pub mod watch;

use crate::{DawApp, TRACK_COLORS};
use eframe::egui::{self, Color32};
use mihray::project::Project;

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

pub fn clip_color(project: &Project, linked_channel: Option<u32>, pattern_id: u32) -> Color32 {
    let index = linked_channel
        .and_then(|id| project.channels.iter().position(|channel| channel.id == id))
        .unwrap_or(pattern_id as usize);
    TRACK_COLORS[index % TRACK_COLORS.len()]
}

pub fn status_bar(app: &mut DawApp, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        let path = app
            .project_path
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| "未打开工程".to_owned());
        ui.label(path);
        if let Some(status) = &app.export_status {
            ui.separator();
            let color = if app.export_failed {
                Color32::from_rgb(235, 100, 100)
            } else {
                Color32::from_gray(190)
            };
            ui.colored_label(color, status);
        }
        if let Some(error) = &app.error {
            ui.separator();
            ui.colored_label(Color32::from_rgb(235, 100, 100), error);
        }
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
        assert_eq!(
            clip_color(&project, Some(9), 0),
            TRACK_COLORS[1 % TRACK_COLORS.len()]
        );
        assert_eq!(
            clip_color(&project, Some(404), 3),
            TRACK_COLORS[3 % TRACK_COLORS.len()]
        );
        assert_eq!(clip_color(&project, None, 0), TRACK_COLORS[0]);
    }

    #[test]
    fn main_view_labels_are_stable() {
        assert_eq!(MainView::Playlist.label(), "播放列表");
        assert_eq!(MainView::Mixer.label(), "Mixer");
    }
}
