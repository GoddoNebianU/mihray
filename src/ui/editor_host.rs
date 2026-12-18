use crate::editor::{EditorAction, EditorChannel, EditorState};
use crate::ui::MainView;
use crate::{transport_bpm, DawApp, PREVIEW_NOTE_SECONDS};
use mihray::arrangement;
use mihray::midi::{self, ParsedMidi};
use mihray::project::{fingerprint, resolve};
use std::path::PathBuf;

impl DawApp {
    pub(crate) fn open_editor(&mut self, pattern_id: u32) {
        if self.project_path.is_none() {
            return;
        }
        let Some(pattern) = self
            .project
            .patterns
            .iter()
            .find(|pattern| pattern.id == pattern_id)
            .cloned()
        else {
            return;
        };
        let Some(parsed) = self.patterns.get(&pattern_id) else {
            self.error = Some(format!("pattern 没有可用的 MIDI: {}", pattern.file));
            return;
        };
        let file = resolve(&self.project_file(), &pattern.file);
        let bpm = transport_bpm(self.project.bpm);
        let linked = self
            .project
            .tracks
            .iter()
            .find(|track| track.clips.iter().any(|clip| clip.pattern == pattern_id))
            .and_then(|track| track.linked_channel);
        let color = super::clip_color(&self.project, linked, pattern_id);
        let mut editor = EditorState::new(
            pattern_id,
            pattern.name.clone(),
            color,
            parsed.notes.clone(),
            bpm,
            parsed.ppq,
        );
        editor.set_clock(self.history_clock.clone());
        editor.set_source(file);
        self.selected_pattern = Some(pattern_id);
        self.editor = Some(editor);
        self.sync_editor_channels();
    }

    fn commit_note_edit(&mut self) -> bool {
        if self.save_editor() {
            return true;
        }
        // 写入失败时让编辑器回到已保存的版本，保留本次操作供重做。
        if let Some(editor) = self.editor.as_mut() {
            editor.menu_undo();
        }
        false
    }

    pub(crate) fn save_editor(&mut self) -> bool {
        let Some(editor) = self.editor.as_ref() else {
            return false;
        };
        let pattern_id = editor.pattern_id;
        let Some(pattern) = self
            .project
            .patterns
            .iter()
            .find(|pattern| pattern.id == pattern_id)
            .cloned()
        else {
            return false;
        };
        let path = resolve(&self.project_file(), &pattern.file);
        let lock = match self.lock_pattern(&path) {
            Ok(lock) => lock,
            Err(error) => {
                self.error = Some(error);
                return false;
            }
        };
        let notes = editor.notes.clone();
        let bpm = transport_bpm(self.project.bpm);
        let ppq = editor.ppq;
        if let Err(err) = midi::write_notes(&path, &notes, bpm, ppq) {
            self.error = Some(err);
            return false;
        }
        self.patterns
            .insert(pattern_id, ParsedMidi::from_notes(notes, bpm, ppq));
        self.fingerprints.insert(path.clone(), fingerprint(&path));
        drop(lock);
        self.apply_schedule();
        true
    }

    pub(crate) fn sync_editor_channels(&mut self) {
        let channels: Vec<EditorChannel> = self
            .project
            .channels
            .iter()
            .map(|channel| EditorChannel {
                midi_channel: channel.midi_channel,
                name: channel.name.clone(),
                articulation: channel.articulation,
            })
            .collect();
        let selected_midi = self
            .selected_channel
            .and_then(|index| self.project.channels.get(index))
            .map(|channel| channel.midi_channel);
        if let Some(editor) = self.editor.as_mut() {
            editor.set_channels(channels);
            if let Some(midi_channel) = selected_midi {
                editor.selected_channel = midi_channel;
            }
            editor.bpm = transport_bpm(self.project.bpm);
        }
    }

    pub(crate) fn select_channel(&mut self, index: usize) {
        let Some(channel) = self.project.channels.get(index) else {
            return;
        };
        let midi_channel = channel.midi_channel;
        self.selected_channel = Some(index);
        if let Some(editor) = self.editor.as_mut() {
            editor.selected_channel = midi_channel;
        }
    }

    pub(crate) fn retarget_editor(&mut self) {
        let Some(pattern_id) = self.editor.as_ref().map(|editor| editor.pattern_id) else {
            return;
        };
        let Some(pattern) = self
            .project
            .patterns
            .iter()
            .find(|pattern| pattern.id == pattern_id)
            .cloned()
        else {
            self.engine.preview_cancel_all();
            self.editor = None;
            return;
        };
        let file = resolve(&self.project_file(), &pattern.file);
        if self
            .editor
            .as_ref()
            .is_some_and(|editor| editor.source() != Some(file.as_path()))
        {
            self.engine.preview_cancel_all();
            self.editor = None;
            return;
        }
        let linked = self
            .project
            .tracks
            .iter()
            .find(|track| track.clips.iter().any(|clip| clip.pattern == pattern_id))
            .and_then(|track| track.linked_channel);
        let color = super::clip_color(&self.project, linked, pattern_id);
        if let Some(editor) = self.editor.as_mut() {
            if editor.name != pattern.name {
                editor.retarget(pattern_id, pattern.name, color);
            }
        }
        self.sync_editor_channels();
    }

    pub(crate) fn sync_editor_from_changed(&mut self, changed_paths: &[PathBuf]) {
        let Some(pattern_id) = self.editor.as_ref().map(|editor| editor.pattern_id) else {
            return;
        };
        if self.editor.as_ref().is_some_and(EditorState::is_dragging) {
            return;
        }
        let Some(pattern) = self
            .project
            .patterns
            .iter()
            .find(|pattern| pattern.id == pattern_id)
            .cloned()
        else {
            self.engine.preview_cancel_all();
            self.editor = None;
            return;
        };
        let path = resolve(&self.project_file(), &pattern.file);
        if !changed_paths.contains(&path) {
            return;
        }
        let Some(parsed) = self.patterns.get(&pattern_id) else {
            return;
        };
        let notes = parsed.notes.clone();
        let bpm = parsed.bpm;
        let ppq = parsed.ppq;
        let project_bpm = transport_bpm(self.project.bpm);
        if let Some(editor) = self.editor.as_mut() {
            editor.apply_external_notes(notes, bpm, ppq);
            editor.bpm = project_bpm;
        }
    }

    pub(crate) fn editor_clip_start_beats(&self, pattern_id: u32) -> Option<f64> {
        self.project
            .tracks
            .iter()
            .flat_map(|track| track.clips.iter())
            .find(|clip| clip.pattern == pattern_id)
            .map(|clip| clip.start)
    }

    pub(crate) fn menu_select_all(&mut self) {
        if let Some(editor) = self.editor.as_mut() {
            editor.menu_select_all();
        }
    }

    pub(crate) fn menu_delete(&mut self) {
        let changed = self
            .editor
            .as_mut()
            .map(|editor| editor.menu_delete())
            .unwrap_or(false);
        if changed {
            self.commit_note_edit();
        }
    }

    pub(crate) fn switch_view(&mut self, view: MainView) {
        if self.editor.is_some() {
            self.engine.preview_cancel_all();
            self.editor = None;
        }
        self.main_view = view;
    }

    pub(crate) fn fit_playlist(&mut self) {
        let total = arrangement::timeline_end_beats(&self.project, &self.patterns).max(8.0);
        self.playlist.fit(total);
    }

    pub(crate) fn handle_editor_action(&mut self, action: EditorAction) {
        let Some(pattern_id) = self.editor.as_ref().map(|editor| editor.pattern_id) else {
            if action.close {
                self.engine.preview_cancel_all();
            }
            return;
        };
        // 撤销/重做交给应用级调度器，由其按序列号决定处理音符还是工程快照。
        if action.undo || action.redo {
            if action.undo {
                self.undo();
            } else {
                self.redo();
            }
            return;
        }
        let bpm = transport_bpm(self.project.bpm);
        let clip_start = self.editor_clip_start_beats(pattern_id);
        if action.play_scene {
            let seconds = clip_start.unwrap_or(0.0) * 60.0 / bpm;
            self.engine.seek(seconds.max(0.0));
        }
        if let Some(beats) = action.seek_beats {
            let absolute = clip_start.unwrap_or(0.0) + beats;
            self.engine.seek((absolute * 60.0 / bpm).max(0.0));
        }
        let saved = !action.changed || self.commit_note_edit();
        if action.play || action.play_scene {
            self.engine.play();
        }
        let channel = self
            .editor
            .as_ref()
            .map(|editor| editor.selected_channel)
            .unwrap_or(0);
        for key in &action.preview_offs {
            self.engine.preview_off(channel, *key);
        }
        for preview in &action.previews {
            if preview.sustained {
                self.engine
                    .preview_hold(channel, preview.key, preview.velocity);
            } else {
                self.engine.preview_on(
                    channel,
                    preview.key,
                    preview.velocity,
                    PREVIEW_NOTE_SECONDS,
                );
            }
        }
        if action.close && saved {
            self.engine.preview_cancel_all();
            self.editor = None;
        }
        if let Some((midi_channel, articulation)) = action.articulation {
            if let Some(channel) = self
                .project
                .channels
                .iter_mut()
                .find(|channel| channel.midi_channel == midi_channel)
            {
                channel.articulation = articulation;
            }
            self.sync_editor_channels();
            self.apply_schedule();
            self.persist();
        }
    }
}
