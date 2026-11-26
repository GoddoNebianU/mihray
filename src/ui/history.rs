use mihray::project::Project;

pub(crate) const PROJECT_HISTORY_LIMIT: usize = 100;

#[derive(Debug, Clone)]
pub(crate) struct ProjectStep {
    pub seq: u64,
    /// 应用该步骤时要恢复的工程快照（撤销/重做都恢复 `before`）。
    pub before: Project,
}

#[derive(Debug, Default)]
pub(crate) struct ProjectHistory {
    pub(crate) undo: Vec<ProjectStep>,
    pub(crate) redo: Vec<ProjectStep>,
}

impl ProjectHistory {
    pub(crate) fn record(&mut self, seq: u64, before: Project) {
        self.undo.push(ProjectStep { seq, before });
        trim(&mut self.undo);
        self.redo.clear();
    }

    pub(crate) fn push_undo(&mut self, step: ProjectStep) {
        self.undo.push(step);
        trim(&mut self.undo);
    }

    pub(crate) fn push_redo(&mut self, step: ProjectStep) {
        self.redo.push(step);
        trim(&mut self.redo);
    }

    pub(crate) fn top_undo_seq(&self) -> Option<u64> {
        self.undo.last().map(|step| step.seq)
    }

    pub(crate) fn top_redo_seq(&self) -> Option<u64> {
        self.redo.last().map(|step| step.seq)
    }

    pub(crate) fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }

    pub(crate) fn clear_redo(&mut self) {
        self.redo.clear();
    }
}

/// 丢弃超过上限的最旧步骤。
fn trim(steps: &mut Vec<ProjectStep>) {
    if steps.len() > PROJECT_HISTORY_LIMIT {
        let excess = steps.len() - PROJECT_HISTORY_LIMIT;
        steps.drain(..excess);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_history_record_caps_at_100() {
        let mut history = ProjectHistory::default();
        for seq in 0..105 {
            history.record(seq, Project::default());
        }
        assert_eq!(history.undo.len(), PROJECT_HISTORY_LIMIT);
        assert_eq!(history.top_undo_seq(), Some(104));
        assert_eq!(history.undo.first().map(|step| step.seq), Some(5));
    }

    #[test]
    fn project_history_record_clears_redo() {
        let mut history = ProjectHistory::default();
        history.push_redo(ProjectStep {
            seq: 1,
            before: Project::default(),
        });
        assert_eq!(history.top_redo_seq(), Some(1));
        history.record(2, Project::default());
        assert!(history.redo.is_empty());
        assert_eq!(history.top_undo_seq(), Some(2));
    }

    #[test]
    fn project_history_push_redo_does_not_clear_undo() {
        let mut history = ProjectHistory::default();
        history.push_undo(ProjectStep {
            seq: 3,
            before: Project::default(),
        });
        history.push_redo(ProjectStep {
            seq: 4,
            before: Project::default(),
        });
        assert_eq!(history.top_undo_seq(), Some(3));
        assert_eq!(history.top_redo_seq(), Some(4));
    }

    #[test]
    fn project_history_top_seq_accessors_and_clear() {
        let mut history = ProjectHistory::default();
        assert_eq!(history.top_undo_seq(), None);
        assert_eq!(history.top_redo_seq(), None);
        history.record(7, Project::default());
        history.push_redo(ProjectStep {
            seq: 8,
            before: Project::default(),
        });
        history.clear_redo();
        assert_eq!(history.top_redo_seq(), None);
        assert_eq!(history.top_undo_seq(), Some(7));
        history.clear();
        assert_eq!(history.top_undo_seq(), None);
        assert_eq!(history.top_redo_seq(), None);
    }
}
