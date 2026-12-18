use crate::{transport_bpm, DawApp};
use mihray::midi::{self, ParsedMidi};
use mihray::project::{self, fingerprint, resolve, Channel, Clip, Pattern, Track};
use mihray::render::{self, ExportOptions};
use std::collections::HashSet;
use std::sync::mpsc;

impl DawApp {
    pub(crate) fn unique_name<'a>(
        &self,
        prefix: &str,
        used: impl Iterator<Item = &'a str>,
    ) -> String {
        let used: HashSet<&str> = used.collect();
        let mut number = 1usize;
        loop {
            let candidate = format!("{prefix} {number}");
            if !used.contains(candidate.as_str()) {
                return candidate;
            }
            number += 1;
        }
    }

    pub(crate) fn add_channel(&mut self) {
        if self.project_path.is_none() {
            return;
        }
        if self.project.channels.len() >= project::MAX_CHANNELS {
            self.error = Some(format!("通道数已达上限 {}", project::MAX_CHANNELS));
            return;
        }
        let mut used = [false; 16];
        for channel in &self.project.channels {
            used[usize::from(channel.midi_channel.min(15))] = true;
        }
        let Some(midi_channel) = (0..16u8).find(|candidate| !used[usize::from(*candidate)]) else {
            self.error = Some("没有空闲 MIDI 通道".to_owned());
            return;
        };
        let id = self
            .project
            .channels
            .iter()
            .map(|channel| channel.id)
            .max()
            .map_or(0, |id| id + 1);
        let name = self.unique_name(
            "Channel",
            self.project
                .channels
                .iter()
                .map(|channel| channel.name.as_str()),
        );
        self.project.channels.push(Channel {
            id,
            name,
            midi_channel,
            ..Channel::default()
        });
        self.selected_channel = Some(self.project.channels.len() - 1);
        self.sync_editor_channels();
        self.apply_schedule();
        self.persist();
    }

    pub(crate) fn add_pattern(&mut self) -> Result<(), String> {
        if self.project_path.is_none() {
            return Err("未打开工程".to_owned());
        }
        let lock = self.lock_current_project()?;
        let id = self
            .project
            .patterns
            .iter()
            .map(|pattern| pattern.id)
            .max()
            .map_or(0, |id| id + 1);
        let project_path = self.project_file();
        let existing: HashSet<std::path::PathBuf> = self
            .project
            .patterns
            .iter()
            .map(|pattern| resolve(&project_path, &pattern.file))
            .collect();
        let file = (0..1000)
            .map(|attempt| project::pattern_file_name(id as usize, attempt))
            .find(|candidate| {
                let path = resolve(&project_path, candidate);
                !existing.contains(&path) && !path.exists()
            })
            .ok_or_else(|| "无法生成唯一的 pattern 文件".to_owned())?;
        let path = resolve(&project_path, &file);
        let bpm = transport_bpm(self.project.bpm);
        midi::write_notes(&path, &[], bpm, 480)?;
        self.patterns
            .insert(id, ParsedMidi::from_notes(Vec::new(), bpm, 480));
        self.fingerprints.insert(path.clone(), fingerprint(&path));
        let name = self.unique_name(
            "Pattern",
            self.project
                .patterns
                .iter()
                .map(|pattern| pattern.name.as_str()),
        );
        self.project.patterns.push(Pattern { id, name, file });
        if let Err(error) = self.persist_locked(lock, true) {
            self.project.patterns.pop();
            self.patterns.remove(&id);
            self.fingerprints.remove(&path);
            return Err(error);
        }
        self.selected_pattern = Some(id);
        self.apply_schedule();
        Ok(())
    }

    pub(crate) fn add_track(&mut self) {
        if self.project_path.is_none() {
            return;
        }
        let id = self
            .project
            .tracks
            .iter()
            .map(|track| track.id)
            .max()
            .map_or(0, |id| id + 1);
        let linked_channel = self
            .selected_channel
            .and_then(|index| self.project.channels.get(index))
            .map(|channel| channel.id);
        let name = self.unique_name(
            "Track",
            self.project.tracks.iter().map(|track| track.name.as_str()),
        );
        self.project.tracks.push(Track {
            id,
            name,
            linked_channel,
            ..Track::default()
        });
        self.selected_track = Some(self.project.tracks.len() - 1);
        self.apply_schedule();
        self.persist();
    }

    pub(crate) fn delete_track(&mut self, index: usize) {
        if index >= self.project.tracks.len() {
            return;
        }
        self.project.tracks.remove(index);
        self.selected_track = if self.project.tracks.is_empty() {
            None
        } else {
            Some(index.min(self.project.tracks.len() - 1))
        };
        self.selected_clip = None;
        self.apply_schedule();
        self.persist();
    }

    pub(crate) fn add_clip_to_selected(&mut self) -> Result<(), String> {
        if self.project_path.is_none() {
            return Err("未打开工程".to_owned());
        }
        let Some(track_index) = self.selected_track else {
            return Err("没有选中的轨道".to_owned());
        };
        let Some(pattern) = self.selected_pattern else {
            return Err("没有选中的 pattern".to_owned());
        };
        let start = super::playlist_geometry::snap_beat(self.playlist.left_beat.max(0.0));
        let Some(track) = self.project.tracks.get_mut(track_index) else {
            return Err("轨道不存在".to_owned());
        };
        track.clips.push(Clip {
            pattern,
            start,
            length: None,
            offset: 0.0,
            muted: false,
        });
        self.selected_clip = Some((track_index, track.clips.len() - 1));
        self.apply_schedule();
        if !self.persist() {
            self.project.tracks[track_index].clips.pop();
            self.selected_clip = None;
            self.apply_schedule();
            return Err(self.error.clone().unwrap_or_else(|| "保存片段失败".into()));
        }
        Ok(())
    }

    pub(crate) fn start_export(&mut self) {
        if self.project_path.is_none() {
            self.error = Some("未打开工程".to_owned());
            return;
        }
        if self.export_job.is_some() {
            return;
        }
        if self.export_path.trim().is_empty() {
            self.error = Some("导出路径不能为空".to_owned());
            return;
        }
        let mut output = resolve(&self.project_file(), &self.export_path);
        output.set_extension(self.export_format.extension());
        let options = ExportOptions {
            output,
            format: self.export_format,
            start: 0.0,
            end: None,
            sample_rate: render::DEFAULT_SAMPLE_RATE,
            tail_seconds: render::DEFAULT_TAIL_SECONDS,
        };
        let project_path = self.project_file();
        let (sender, receiver) = mpsc::channel();
        std::thread::spawn(move || {
            let _ = sender.send(render::export_project(&project_path, &options));
        });
        self.export_job = Some(receiver);
        self.export_status = Some("导出中…".to_owned());
        self.export_failed = false;
        self.error = None;
    }

    pub(crate) fn poll_export(&mut self) {
        let Some(receiver) = self.export_job.take() else {
            return;
        };
        match receiver.try_recv() {
            Ok(Ok(report)) => {
                self.export_status = Some(format!("已导出 {:.2}s", report.duration));
                self.export_failed = false;
                self.error = None;
            }
            Ok(Err(error)) => {
                self.export_status = Some("导出失败".to_owned());
                self.export_failed = true;
                self.error = Some(error);
            }
            Err(mpsc::TryRecvError::Empty) => self.export_job = Some(receiver),
            Err(mpsc::TryRecvError::Disconnected) => {
                self.export_status = Some("导出失败".to_owned());
                self.export_failed = true;
                self.error = Some("导出线程意外结束".to_owned());
            }
        }
    }
}
