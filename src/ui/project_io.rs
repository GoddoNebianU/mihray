use crate::{transport_bpm, DawApp};
use mihray::arrangement;
use mihray::midi;
use mihray::project::{self, fingerprint, resolve, Project};
use std::collections::HashSet;
use std::path::PathBuf;
use std::time::Duration;

impl DawApp {
    pub(crate) fn apply_schedule(&mut self) {
        if self.project_path.is_none() {
            self.engine.set_schedule(Vec::new(), 0.0, Vec::new());
            return;
        }
        let bpm = transport_bpm(self.project.bpm);
        let events = arrangement::build_schedule(&self.project, &self.patterns, bpm);
        let duration = arrangement::timeline_end_beats(&self.project, &self.patterns) * 60.0 / bpm;
        let channels = self.channel_states();
        self.engine.set_schedule(events, duration, channels);
        if let Some(editor) = self.editor.as_mut() {
            editor.bpm = bpm;
        }
    }

    pub(crate) fn apply_soundfont(&mut self) {
        if self.project_path.is_none() {
            return;
        }
        let soundfont = resolve(&self.project_file(), &self.project.soundfont);
        if soundfont == self.soundfont_path {
            return;
        }
        match self
            .engine
            .reload_soundfont(&soundfont, &self.channel_states())
        {
            Ok(()) => self.soundfont_path = soundfont,
            Err(err) => self.error = Some(err),
        }
    }

    pub(crate) fn load_patterns(&mut self) -> Vec<PathBuf> {
        if self.project_path.is_none() {
            return Vec::new();
        }
        let mut changed = Vec::new();
        let mut used = HashSet::new();
        let project_path = self.project_file();
        for pattern in &self.project.patterns {
            if pattern.file.is_empty() {
                self.patterns.remove(&pattern.id);
                continue;
            }
            let path = resolve(&project_path, &pattern.file);
            used.insert(path.clone());
            let current = fingerprint(&path);
            if self.fingerprints.get(&path) == Some(&current)
                && self.patterns.contains_key(&pattern.id)
            {
                continue;
            }
            match midi::parse_file(&path) {
                Ok(parsed) => {
                    self.patterns.insert(pattern.id, parsed);
                    changed.push(path.clone());
                    self.error = None;
                }
                Err(err) => {
                    self.patterns.remove(&pattern.id);
                    self.error = Some(err);
                }
            }
            self.fingerprints.insert(path, current);
        }
        let active: HashSet<u32> = self
            .project
            .patterns
            .iter()
            .map(|pattern| pattern.id)
            .collect();
        self.patterns.retain(|id, _| active.contains(id));
        self.fingerprints.retain(|path, _| used.contains(path));
        changed
    }

    pub(crate) fn persist(&mut self) -> bool {
        self.persist_inner(true)
    }

    pub(crate) fn persist_quiet(&mut self) -> bool {
        self.persist_inner(false)
    }

    fn persist_inner(&mut self, record: bool) -> bool {
        let Some(path) = self.project_path.clone() else {
            return false;
        };
        let lock = match project::ProjectLock::acquire_timeout(&path, Duration::from_millis(500)) {
            Ok(lock) => lock,
            Err(err) => {
                self.error = Some(err);
                return false;
            }
        };
        let result = project::save(&path, &self.project);
        drop(lock);
        match result {
            Ok(()) => {
                self.project_fingerprint = fingerprint(&path);
                if should_record(record, &self.project, &self.base_project) {
                    self.project_history
                        .record(self.history_clock.next(), self.base_project.clone());
                    if let Some(editor) = self.editor.as_mut() {
                        editor.clear_redo();
                    }
                }
                self.base_project = self.project.clone();
                true
            }
            Err(err) => {
                self.error = Some(err);
                false
            }
        }
    }
}

fn should_record(recording: bool, project: &Project, base: &Project) -> bool {
    recording && project != base
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn should_record_only_when_recording_and_changed() {
        let base = Project::default();
        let mut changed = Project::default();
        changed.bpm = 140.0;
        assert!(should_record(true, &changed, &base));
        assert!(!should_record(true, &base, &base));
        assert!(!should_record(false, &changed, &base));
        assert!(!should_record(false, &base, &base));
    }
}
