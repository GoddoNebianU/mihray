use crate::DawApp;
use mihray::project::{self, fingerprint, Project};

use super::history::ProjectStep;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UndoChoice {
    None,
    Editor,
    Project,
}

/// 撤销取序列号更大的那个（最新动作）。并列时取 `Project`，仅保证确定性。
pub(crate) fn pick_undo(editor: Option<u64>, project: Option<u64>) -> UndoChoice {
    match (editor, project) {
        (None, None) => UndoChoice::None,
        (Some(_), None) => UndoChoice::Editor,
        (None, Some(_)) => UndoChoice::Project,
        (Some(editor), Some(project)) => {
            if editor > project {
                UndoChoice::Editor
            } else {
                UndoChoice::Project
            }
        }
    }
}

/// 重做取序列号更小的那个（被撤销的动作按升序回放）。并列时取 `Project`。
pub(crate) fn pick_redo(editor: Option<u64>, project: Option<u64>) -> UndoChoice {
    match (editor, project) {
        (None, None) => UndoChoice::None,
        (Some(_), None) => UndoChoice::Editor,
        (None, Some(_)) => UndoChoice::Project,
        (Some(editor), Some(project)) => {
            if editor < project {
                UndoChoice::Editor
            } else {
                UndoChoice::Project
            }
        }
    }
}

impl DawApp {
    /// 手势、对话框或编辑器属性窗口占用输入时，应用级撤销/重做应让路。
    pub(crate) fn undo_blocked(&self) -> bool {
        self.playlist.drag.is_some()
            || self.dialog.is_some()
            || self.editor.as_ref().is_some_and(|e| e.blocks_shortcuts())
    }

    pub(crate) fn can_undo(&self) -> bool {
        self.editor
            .as_ref()
            .and_then(|e| e.top_undo_seq())
            .is_some()
            || self.project_history.top_undo_seq().is_some()
    }

    pub(crate) fn can_redo(&self) -> bool {
        self.editor
            .as_ref()
            .and_then(|e| e.top_redo_seq())
            .is_some()
            || self.project_history.top_redo_seq().is_some()
    }

    pub(crate) fn undo(&mut self) -> bool {
        if self.undo_blocked() {
            return false;
        }
        if self.project_path.is_none() {
            return false;
        }
        // TOCTOU 守卫：磁盘工程被外部改动过时，旧快照不可信，直接丢弃历史。
        let current = fingerprint(&self.project_file());
        if current != self.project_fingerprint {
            self.project_history.clear();
            if let Some(editor) = self.editor.as_mut() {
                editor.clear_redo();
            }
            return false;
        }
        let editor_seq = self.editor.as_ref().and_then(|e| e.top_undo_seq());
        let project_seq = self.project_history.top_undo_seq();
        match pick_undo(editor_seq, project_seq) {
            UndoChoice::Editor => self.undo_notes_step(),
            UndoChoice::Project => self.undo_project_step(),
            UndoChoice::None => false,
        }
    }

    pub(crate) fn redo(&mut self) -> bool {
        if self.undo_blocked() {
            return false;
        }
        if self.project_path.is_none() {
            return false;
        }
        // 与撤销一致的 TOCTOU 守卫：外部改动后旧快照不可回放。
        let current = fingerprint(&self.project_file());
        if current != self.project_fingerprint {
            self.project_history.clear();
            if let Some(editor) = self.editor.as_mut() {
                editor.clear_redo();
            }
            return false;
        }
        let editor_seq = self.editor.as_ref().and_then(|e| e.top_redo_seq());
        let project_seq = self.project_history.top_redo_seq();
        match pick_redo(editor_seq, project_seq) {
            UndoChoice::Editor => self.redo_notes_step(),
            UndoChoice::Project => self.redo_project_step(),
            UndoChoice::None => false,
        }
    }

    fn undo_notes_step(&mut self) -> bool {
        let changed = self
            .editor
            .as_mut()
            .map(|e| e.menu_undo())
            .unwrap_or(false);
        if changed {
            self.save_editor();
        }
        changed
    }

    fn redo_notes_step(&mut self) -> bool {
        let changed = self
            .editor
            .as_mut()
            .map(|e| e.menu_redo())
            .unwrap_or(false);
        if changed {
            self.save_editor();
        }
        changed
    }

    fn undo_project_step(&mut self) -> bool {
        let Some(step) = self.project_history.undo.last() else {
            return false;
        };
        let (seq, target) = (step.seq, step.before.clone());
        let current = self.project.clone();
        if !self.restore_project(target) {
            return false;
        }
        self.project_history.undo.pop();
        self.project_history.push_redo(ProjectStep { seq, before: current });
        true
    }

    fn redo_project_step(&mut self) -> bool {
        let Some(step) = self.project_history.redo.pop() else {
            return false;
        };
        let (seq, target) = (step.seq, step.before);
        let current = self.project.clone();
        // 保留快照副本，失败时原样放回重做栈，两栈保持不动。
        if !self.restore_project(target.clone()) {
            self.project_history.push_redo(ProjectStep {
                seq,
                before: target,
            });
            return false;
        }
        self.project_history.push_undo(ProjectStep { seq, before: current });
        true
    }

    fn restore_project(&mut self, target: Project) -> bool {
        // 回退后的工程仍须满足 v2 不变量（删除后复用 MIDI 通道等场景）。
        let target = match project::normalize_project(target) {
            Ok(project) => project,
            Err(err) => {
                self.error = Some(format!("撤销目标工程无效: {err}"));
                return false;
            }
        };
        let previous = std::mem::replace(&mut self.project, target);
        self.rebuild_after_project_change();
        if self.persist_quiet() {
            true
        } else {
            self.project = previous;
            self.rebuild_after_project_change();
            false
        }
    }

    /// 工程快照替换后的重建顺序有依赖：先校正选择、再加载模式、
    /// 重定向编辑器，最后同步音源/循环/调度/通道，避免读到旧状态。
    fn rebuild_after_project_change(&mut self) {
        self.clamp_selection();
        self.load_patterns();
        self.retarget_editor();
        self.apply_soundfont();
        self.engine.set_loop(self.project.loop_playback);
        self.apply_schedule();
        self.sync_editor_channels();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pick_undo_prefers_newer_seq() {
        assert_eq!(pick_undo(Some(2), Some(5)), UndoChoice::Project);
        assert_eq!(pick_undo(Some(5), Some(2)), UndoChoice::Editor);
    }

    #[test]
    fn pick_redo_prefers_older_seq() {
        assert_eq!(pick_redo(Some(2), Some(5)), UndoChoice::Editor);
        assert_eq!(pick_redo(Some(5), Some(2)), UndoChoice::Project);
    }

    #[test]
    fn pick_none_when_empty() {
        assert_eq!(pick_undo(None, None), UndoChoice::None);
        assert_eq!(pick_undo(Some(1), None), UndoChoice::Editor);
        assert_eq!(pick_undo(None, Some(1)), UndoChoice::Project);
        assert_eq!(pick_redo(None, None), UndoChoice::None);
        assert_eq!(pick_redo(Some(1), None), UndoChoice::Editor);
        assert_eq!(pick_redo(None, Some(1)), UndoChoice::Project);
    }

    #[test]
    fn pick_prefers_project_on_tie() {
        assert_eq!(pick_undo(Some(4), Some(4)), UndoChoice::Project);
        assert_eq!(pick_redo(Some(4), Some(4)), UndoChoice::Project);
    }
}
