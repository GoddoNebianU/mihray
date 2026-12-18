use crate::DawApp;
use mihray::project::{self, fingerprint, Project};

use super::history::Direction;

impl Direction {
    fn apply(self, editor: &mut crate::EditorState) -> bool {
        match self {
            Self::Undo => editor.menu_undo(),
            Self::Redo => editor.menu_redo(),
        }
    }
}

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
        self.apply_history(Direction::Undo)
    }

    pub(crate) fn redo(&mut self) -> bool {
        self.apply_history(Direction::Redo)
    }

    fn apply_history(&mut self, direction: Direction) -> bool {
        if self.undo_blocked() || self.project_path.is_none() {
            return false;
        }
        if fingerprint(&self.project_file()) != self.project_fingerprint {
            self.error = Some("工程已被外部修改，请等待重新加载".into());
            return false;
        }
        let choice = match direction {
            Direction::Undo => pick_undo(
                self.editor.as_ref().and_then(|e| e.top_undo_seq()),
                self.project_history.top_undo_seq(),
            ),
            Direction::Redo => pick_redo(
                self.editor.as_ref().and_then(|e| e.top_redo_seq()),
                self.project_history.top_redo_seq(),
            ),
        };
        match choice {
            UndoChoice::None => false,
            UndoChoice::Editor => {
                let Some(editor) = self.editor.as_mut() else {
                    return false;
                };
                if !direction.apply(editor) {
                    return false;
                }
                if self.save_editor() {
                    return true;
                }
                if let Some(editor) = self.editor.as_mut() {
                    direction.reverse().apply(editor);
                }
                false
            }
            UndoChoice::Project => {
                let Some(step) = self.project_history.peek(direction).cloned() else {
                    return false;
                };
                let current = self.project.clone();
                if !self.restore_project(step.before) {
                    return false;
                }
                self.project_history.commit(direction, current);
                true
            }
        }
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
        if self.persist_quiet() {
            self.rebuild_after_project_change();
            true
        } else {
            self.project = previous;
            false
        }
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
