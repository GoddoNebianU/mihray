use crate::{transport_bpm, DawApp};
use mihray::arrangement;
use mihray::midi;
use mihray::project::{self, fingerprint, resolve, Project};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

fn check_revision(path: &Path, expected: Option<project::Fingerprint>) -> Result<(), String> {
    if fingerprint(path) != expected {
        return Err(format!(
            "{} 已被外部修改，已阻止覆盖，请检查重新加载的内容",
            path.display()
        ));
    }
    Ok(())
}

impl DawApp {
    pub(super) fn lock_current_project(&self) -> Result<project::ProjectLock, String> {
        let path = self.project_path.as_deref().ok_or("未打开工程")?;
        let lock = project::ProjectLock::acquire_timeout(path, Duration::from_millis(500))?;
        check_revision(path, self.project_fingerprint)?;
        Ok(lock)
    }

    pub(super) fn lock_pattern(&self, path: &Path) -> Result<project::ProjectLock, String> {
        let lock = self.lock_current_project()?;
        let expected = self.fingerprints.get(path).copied().flatten();
        if expected.is_none() {
            return Err(format!("无法验证 MIDI 文件: {}", path.display()));
        }
        check_revision(path, expected)?;
        Ok(lock)
    }

    /// 工程快照替换后的重建顺序有依赖：先校正选择、再加载模式、
    /// 重定向编辑器，最后同步音源/循环/调度/通道，避免读到旧状态。
    pub(super) fn rebuild_after_project_change(&mut self) {
        self.clamp_selection();
        let changed = self.load_patterns();
        self.retarget_editor();
        self.apply_soundfont();
        self.engine.set_loop(self.project.loop_playback);
        self.apply_schedule();
        self.sync_editor_channels();
        self.sync_editor_from_changed(&changed);
    }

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
                }
                Err(err) => {
                    if self.patterns.remove(&pattern.id).is_some() {
                        changed.push(path.clone());
                    }
                    self.error = Some(err);
                    self.fingerprints.remove(&path);
                    continue;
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
        let result = self
            .lock_current_project()
            .and_then(|lock| self.persist_locked(lock, record));
        if let Err(error) = result {
            self.error = Some(error);
            return false;
        }
        true
    }

    pub(super) fn persist_locked(
        &mut self,
        lock: project::ProjectLock,
        record: bool,
    ) -> Result<(), String> {
        let path = self.project_file();
        project::save(&path, &self.project)?;
        self.project_fingerprint = fingerprint(&path);
        drop(lock);
        if should_record(record, &self.project, &self.base_project) {
            self.project_history
                .record(self.history_clock.next(), self.base_project.clone());
            if let Some(editor) = self.editor.as_mut() {
                editor.clear_redo();
            }
        }
        self.base_project = self.project.clone();
        Ok(())
    }
}

fn should_record(recording: bool, project: &Project, base: &Project) -> bool {
    recording && project != base
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_revision_rejects_replacement_and_deletion() {
        let path = std::env::temp_dir().join(format!("mihray-revision-{}", std::process::id()));
        std::fs::write(&path, b"a").unwrap();
        let saved = fingerprint(&path);
        assert!(check_revision(&path, saved).is_ok());
        std::fs::write(&path, b"longer").unwrap();
        assert!(check_revision(&path, saved).is_err());
        std::fs::remove_file(&path).unwrap();
        assert!(check_revision(&path, saved).is_err());
    }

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
