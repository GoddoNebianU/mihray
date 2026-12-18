use crate::DawApp;
use mihray::project::{self, Project, ProjectLock};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub(crate) fn normalize_project_path(path: PathBuf) -> PathBuf {
    let trailing_separator = path.to_string_lossy().ends_with(std::path::MAIN_SEPARATOR);
    if path.is_dir() || trailing_separator {
        path.join("project.json")
    } else {
        path
    }
}

fn absolute_path(path: PathBuf) -> PathBuf {
    if path.is_absolute() {
        path
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(&path))
            .unwrap_or(path)
    }
}

impl DawApp {
    pub(crate) fn new_project(&mut self, path: PathBuf, overwrite: bool) -> Result<(), String> {
        let path = normalize_project_path(path);
        if path.as_os_str().is_empty() {
            return Err("工程路径不能为空".to_owned());
        }
        project::ensure_parent_dir(&path)?;
        let project = Project::default();
        let lock = ProjectLock::acquire_timeout(&path, Duration::from_millis(500))?;
        if path.exists() && !overwrite {
            return Err(format!("{} 已存在；勾选覆盖后才能写入", path.display()));
        }
        project::save(&path, &project)?;
        let saved = project::fingerprint(&path);
        drop(lock);
        self.switch_project(path, project, saved);
        Ok(())
    }

    pub(crate) fn open_project_path(&mut self, path: PathBuf) -> Result<(), String> {
        let path = normalize_project_path(path);
        if !path.exists() {
            return Err(format!("工程不存在: {}", path.display()));
        }
        let lock = ProjectLock::acquire_timeout(&path, Duration::from_millis(500))?;
        let project = project::load(&path)?;
        let saved = project::fingerprint(&path);
        drop(lock);
        self.switch_project(path, project, saved);
        Ok(())
    }

    pub(crate) fn save_project_as(&mut self, path: PathBuf) -> Result<(), String> {
        let path = normalize_project_path(path);
        if path.as_os_str().is_empty() {
            return Err("工程路径不能为空".to_owned());
        }
        let Some(old_path) = self.project_path.clone() else {
            return Err("未打开工程".to_owned());
        };
        if path == old_path {
            if self.persist() {
                return Ok(());
            }
            return Err(self
                .error
                .clone()
                .unwrap_or_else(|| "保存工程失败".to_owned()));
        }

        let mut target = self.project.clone();
        let old_dir = project::project_dir(&old_path).to_path_buf();
        let new_dir = project::project_dir(&path).to_path_buf();
        if old_dir != new_dir {
            for pattern in &mut target.patterns {
                if !pattern.file.is_empty() && !Path::new(&pattern.file).is_absolute() {
                    pattern.file = absolute_path(project::resolve(&old_path, &pattern.file))
                        .to_string_lossy()
                        .into_owned();
                }
            }
            if !target.soundfont.is_empty() && !Path::new(&target.soundfont).is_absolute() {
                target.soundfont = absolute_path(project::resolve(&old_path, &target.soundfont))
                    .to_string_lossy()
                    .into_owned();
            }
        }

        project::ensure_parent_dir(&path)?;
        let lock = ProjectLock::acquire_timeout(&path, Duration::from_millis(500))?;
        let result = project::save(&path, &target);
        result?;
        let saved = project::fingerprint(&path);
        drop(lock);

        // 目标路径改变：旧的相对路径快照失效，清空工程与钢琴卷帘的历史
        self.project_history.clear();
        if let Some(editor) = self.editor.as_mut() {
            editor.clear_history();
        }

        self.project = target;
        self.project_path = Some(path.clone());
        self.project_fingerprint = saved;
        self.base_project = self.project.clone();
        if let Some(editor) = self.editor.as_mut() {
            if let Some(pattern) = self
                .project
                .patterns
                .iter()
                .find(|pattern| pattern.id == editor.pattern_id)
            {
                editor.set_source(project::resolve(&path, &pattern.file));
            }
        }
        self.load_patterns();
        self.apply_soundfont();
        self.apply_schedule();
        Ok(())
    }

    pub(crate) fn close_project(&mut self) -> bool {
        if self.project_path.is_some() && !self.persist() {
            return false;
        }
        self.engine.stop();
        self.engine.preview_cancel_all();
        self.engine.set_schedule(Vec::new(), 0.0, Vec::new());
        self.editor = None;
        // 工程已关闭：清空工程级撤销历史
        self.project_history.clear();
        self.patterns.clear();
        self.fingerprints.clear();
        self.project_path = None;
        self.project_fingerprint = None;
        self.project = Project::default();
        self.base_project = Project::default();
        self.selected_channel = None;
        self.selected_pattern = None;
        self.selected_track = None;
        self.selected_clip = None;
        self.renaming_channel = None;
        self.rename_buffer.clear();
        self.rename_needs_focus = false;
        self.dialog = None;
        self.playlist.reset_view();
        self.error = None;
        self.export_status = None;
        self.export_failed = false;
        self.export_job = None;
        true
    }

    fn switch_project(
        &mut self,
        path: PathBuf,
        project: Project,
        saved: Option<project::Fingerprint>,
    ) {
        // 工程身份改变：清空工程级撤销历史
        self.project_history.clear();
        self.engine.stop();
        self.engine.preview_cancel_all();
        self.editor = None;
        self.patterns.clear();
        self.fingerprints.clear();
        self.error = None;
        self.project = project;
        self.base_project = self.project.clone();
        self.project_path = Some(path.clone());
        self.project_fingerprint = saved;
        self.selected_channel = (!self.project.channels.is_empty()).then_some(0);
        self.selected_pattern = self.project.patterns.first().map(|pattern| pattern.id);
        self.selected_track = (!self.project.tracks.is_empty()).then_some(0);
        self.selected_clip = None;
        self.renaming_channel = None;
        self.rename_buffer.clear();
        self.rename_needs_focus = false;
        self.playlist.reset_view();
        self.export_status = None;
        self.export_failed = false;
        self.rebuild_after_project_change();
    }

    pub(crate) fn apply_project_settings(
        &mut self,
        key: &str,
        soundfont: &str,
    ) -> Result<(), String> {
        if !project::is_valid_key(key) {
            return Err(format!("无效调号: {key}"));
        }
        let soundfont = soundfont.trim();
        if soundfont.is_empty() {
            return Err("SoundFont 路径不能为空".to_owned());
        }
        self.project.key = key.to_owned();
        self.project.soundfont = soundfont.to_owned();
        self.apply_soundfont();
        self.apply_schedule();
        if !self.persist() {
            return Err(self
                .error
                .clone()
                .unwrap_or_else(|| "保存工程失败".to_owned()));
        }
        Ok(())
    }
}
