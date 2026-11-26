use super::dialogs::{Dialog, ExportState, PathState, SettingsState};
use super::props::{ChannelDialog, ClipDialog, PatternDialog, TrackDialog};
use crate::DawApp;
use std::path::{Path, PathBuf};

impl DawApp {
    pub(crate) fn default_project_dir(&self) -> PathBuf {
        self.project_path
            .as_ref()
            .and_then(|path| path.parent())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."))
    }

    pub(crate) fn open_new_dialog(&mut self) {
        let path = self
            .default_project_dir()
            .join("new-project.json")
            .display()
            .to_string();
        self.dialog = Some(Dialog::New(PathState::new(path, false)));
    }

    pub(crate) fn open_open_dialog(&mut self) {
        let path = self
            .project_path
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| "project.json".to_owned());
        self.dialog = Some(Dialog::Open(PathState::new(path, false)));
    }

    pub(crate) fn open_save_as_dialog(&mut self) {
        let Some(path) = self.project_path.as_ref() else {
            return;
        };
        self.dialog = Some(Dialog::SaveAs(PathState::new(
            path.display().to_string(),
            false,
        )));
    }

    pub(crate) fn open_settings_dialog(&mut self) {
        if self.project_path.is_none() {
            return;
        }
        self.dialog = Some(Dialog::Settings(SettingsState {
            key: self.project.key.clone(),
            soundfont: self.project.soundfont.clone(),
            error: None,
        }));
    }

    pub(crate) fn open_export_dialog(&mut self) {
        if self.project_path.is_none() {
            return;
        }
        self.dialog = Some(Dialog::Export(ExportState {
            path: self.export_path.clone(),
            format: self.export_format,
        }));
    }

    pub(crate) fn open_channel_dialog(&mut self, index: usize) {
        if let Some(channel) = self.project.channels.get(index) {
            self.dialog = Some(Dialog::Channel(ChannelDialog::new(index, channel)));
        }
    }

    pub(crate) fn open_pattern_dialog_by_id(&mut self, id: u32) {
        let Some(index) = self
            .project
            .patterns
            .iter()
            .position(|pattern| pattern.id == id)
        else {
            return;
        };
        let dialog = PatternDialog::new(index, &self.project.patterns[index]);
        self.dialog = Some(Dialog::Pattern(dialog));
    }

    pub(crate) fn open_track_dialog(&mut self, index: usize) {
        let Some(track) = self.project.tracks.get(index) else {
            return;
        };
        self.dialog = Some(Dialog::Track(TrackDialog {
            index,
            name: track.name.clone(),
            linked: track.linked_channel,
            muted: track.muted,
            solo: track.solo,
            error: None,
        }));
    }

    pub(crate) fn open_clip_dialog(&mut self, track: usize, clip: usize) {
        let Some(clip_data) = self
            .project
            .tracks
            .get(track)
            .and_then(|row| row.clips.get(clip))
        else {
            return;
        };
        self.dialog = Some(Dialog::Clip(ClipDialog {
            track,
            clip,
            pattern: clip_data.pattern,
            start: clip_data.start,
            length: clip_data.length,
            offset: clip_data.offset,
            muted: clip_data.muted,
            error: None,
        }));
    }
}
