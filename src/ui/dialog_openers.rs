use super::dialogs::{Dialog, ExportState, PathState, SettingsState};
use super::props::{ChannelDialog, ClipDialog, PatternDialog, TrackDialog};
use crate::DawApp;
use std::path::{Path, PathBuf};
use std::sync::mpsc::TryRecvError;
use std::time::Duration;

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
        if self.open_picker.is_some() {
            return;
        }
        let directory = self.picker_directory();
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let picked = rfd::FileDialog::new()
                .set_title("打开工程")
                .add_filter("工程", &["json"])
                .set_directory(directory)
                .pick_file();
            let _ = sender.send(picked);
        });
        self.open_picker = Some(receiver);
    }

    pub(crate) fn poll_open_picker(&mut self, ctx: &eframe::egui::Context) {
        let picked = self
            .open_picker
            .as_ref()
            .map(std::sync::mpsc::Receiver::try_recv);
        match picked {
            Some(Ok(Some(path))) => {
                self.open_picker = None;
                if let Err(error) = self.open_project_path(path) {
                    self.error = Some(error);
                }
            }
            Some(Ok(None)) | Some(Err(TryRecvError::Disconnected)) => self.open_picker = None,
            Some(Err(TryRecvError::Empty)) => {
                ctx.request_repaint_after(Duration::from_millis(50));
            }
            None => {}
        }
    }

    fn picker_directory(&self) -> PathBuf {
        let directory = self
            .project_path
            .as_ref()
            .and_then(|path| path.parent())
            .filter(|path| !path.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        std::env::current_dir()
            .map(|cwd| cwd.join(&directory))
            .unwrap_or(directory)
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
