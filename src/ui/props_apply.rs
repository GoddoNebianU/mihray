use super::props::{ChannelDialog, ClipDialog, PatternDialog, TrackDialog};
use crate::DawApp;
use mihray::project;

impl DawApp {
    pub(crate) fn apply_channel_dialog(&mut self, dialog: &ChannelDialog) -> Result<(), String> {
        let name = dialog.draft.name.trim();
        if name.is_empty() {
            return Err("通道名称不能为空".to_owned());
        }
        if self
            .project
            .channels
            .iter()
            .enumerate()
            .any(|(index, channel)| {
                index != dialog.index && channel.midi_channel == dialog.draft.midi_channel
            })
        {
            return Err(format!(
                "MIDI 通道 {} 已被占用",
                dialog.draft.midi_channel + 1
            ));
        }
        if self
            .project
            .channels
            .iter()
            .enumerate()
            .any(|(index, channel)| index != dialog.index && channel.name == name)
        {
            return Err("通道名称已存在".to_owned());
        }
        let Some(channel) = self.project.channels.get_mut(dialog.index) else {
            return Err("通道不存在".to_owned());
        };
        channel.name = name.to_owned();
        channel.midi_channel = dialog.draft.midi_channel;
        channel.program =
            project::clamp_program_for_channel(dialog.draft.midi_channel, dialog.draft.program);
        channel.volume = dialog.draft.volume.clamp(0.0, 1.0);
        channel.pan = dialog.draft.pan.clamp(-1.0, 1.0);
        channel.muted = dialog.draft.muted;
        channel.solo = dialog.draft.solo;
        channel.articulation = dialog.draft.articulation;
        self.sync_editor_channels();
        self.apply_schedule();
        if !self.persist() {
            return Err(self
                .error
                .clone()
                .unwrap_or_else(|| "保存工程失败".to_owned()));
        }
        Ok(())
    }

    pub(crate) fn apply_pattern_dialog(&mut self, dialog: &PatternDialog) -> Result<(), String> {
        let name = dialog.name.trim();
        if name.is_empty() {
            return Err("Pattern 名称不能为空".to_owned());
        }
        let file = dialog.file.trim();
        if file.is_empty() {
            return Err("MIDI 文件路径不能为空".to_owned());
        }
        if self
            .project
            .patterns
            .iter()
            .enumerate()
            .any(|(index, pattern)| index != dialog.index && pattern.name == name)
        {
            return Err("Pattern 名称已存在".to_owned());
        }
        let path = self.project_file();
        let target = project::resolve(&path, file);
        if project::pattern_referenced(&self.project, &path, &target, Some(dialog.index)) {
            return Err(format!(
                "MIDI 文件已被其他 Pattern 使用: {}",
                target.display()
            ));
        }
        let Some(pattern) = self.project.patterns.get_mut(dialog.index) else {
            return Err("Pattern 不存在".to_owned());
        };
        let previous = pattern.clone();
        pattern.name = name.to_owned();
        pattern.file = file.to_owned();
        if !self.persist() {
            self.project.patterns[dialog.index] = previous;
            return Err(self
                .error
                .clone()
                .unwrap_or_else(|| "保存工程失败".to_owned()));
        }
        if previous.file != file {
            self.fingerprints.clear();
        }
        self.rebuild_after_project_change();
        Ok(())
    }

    pub(crate) fn apply_track_dialog(&mut self, dialog: &TrackDialog) -> Result<(), String> {
        let name = dialog.name.trim();
        if name.is_empty() {
            return Err("轨道名称不能为空".to_owned());
        }
        if self
            .project
            .tracks
            .iter()
            .enumerate()
            .any(|(index, track)| index != dialog.index && track.name == name)
        {
            return Err("轨道名称已存在".to_owned());
        }
        if let Some(id) = dialog.linked {
            if !self.project.channels.iter().any(|channel| channel.id == id) {
                return Err("链接的通道不存在".to_owned());
            }
        }
        let Some(track) = self.project.tracks.get_mut(dialog.index) else {
            return Err("轨道不存在".to_owned());
        };
        track.name = name.to_owned();
        track.linked_channel = dialog.linked;
        track.muted = dialog.muted;
        track.solo = dialog.solo;
        self.apply_schedule();
        if !self.persist() {
            return Err(self
                .error
                .clone()
                .unwrap_or_else(|| "保存工程失败".to_owned()));
        }
        Ok(())
    }

    pub(crate) fn apply_clip_dialog(&mut self, dialog: &ClipDialog) -> Result<(), String> {
        if !self
            .project
            .patterns
            .iter()
            .any(|pattern| pattern.id == dialog.pattern)
        {
            return Err("Pattern 不存在".to_owned());
        }
        if !dialog.start.is_finite() || dialog.start < 0.0 {
            return Err("起始拍必须是非负有限数".to_owned());
        }
        if !dialog.offset.is_finite() || dialog.offset < 0.0 {
            return Err("偏移必须是非负有限数".to_owned());
        }
        if let Some(length) = dialog.length {
            if !length.is_finite() || length <= 0.0 {
                return Err("长度必须是正有限数".to_owned());
            }
        }
        let Some(clip) = self
            .project
            .tracks
            .get_mut(dialog.track)
            .and_then(|track| track.clips.get_mut(dialog.clip))
        else {
            return Err("Clip 不存在".to_owned());
        };
        clip.pattern = dialog.pattern;
        clip.start = dialog.start;
        clip.length = dialog.length;
        clip.offset = dialog.offset;
        clip.muted = dialog.muted;
        self.apply_schedule();
        if !self.persist() {
            return Err(self
                .error
                .clone()
                .unwrap_or_else(|| "保存工程失败".to_owned()));
        }
        Ok(())
    }

    pub(crate) fn delete_channel_by_id(&mut self, id: u32) {
        let Some(index) = self
            .project
            .channels
            .iter()
            .position(|channel| channel.id == id)
        else {
            return;
        };
        self.project.channels.remove(index);
        for track in &mut self.project.tracks {
            if track.linked_channel == Some(id) {
                track.linked_channel = None;
            }
        }
        self.selected_channel = if self.project.channels.is_empty() {
            None
        } else {
            Some(index.min(self.project.channels.len() - 1))
        };
        self.renaming_channel = None;
        self.sync_editor_channels();
        self.apply_schedule();
        self.persist();
    }

    pub(crate) fn delete_pattern_by_id(&mut self, id: u32) {
        let Some(index) = self
            .project
            .patterns
            .iter()
            .position(|pattern| pattern.id == id)
        else {
            return;
        };
        self.project.patterns.remove(index);
        for track in &mut self.project.tracks {
            track.clips.retain(|clip| clip.pattern != id);
        }
        self.patterns.remove(&id);
        self.selected_pattern = self.project.patterns.first().map(|pattern| pattern.id);
        self.selected_clip = None;
        if self
            .editor
            .as_ref()
            .is_some_and(|editor| editor.pattern_id == id)
        {
            self.engine.preview_cancel_all();
            self.editor = None;
        }
        self.apply_schedule();
        self.persist();
    }
}
