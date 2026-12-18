use crate::{DawApp, WATCH_INTERVAL};
use mihray::project::{self, fingerprint, Project};
use std::time::Instant;

type SelectionIndices = (
    Option<usize>,
    Option<u32>,
    Option<usize>,
    Option<(usize, usize)>,
);

fn clamp_selection_indices(
    project: &Project,
    channel: Option<usize>,
    pattern: Option<u32>,
    track: Option<usize>,
    clip: Option<(usize, usize)>,
) -> SelectionIndices {
    let channel = channel.filter(|index| *index < project.channels.len());
    let pattern = pattern
        .filter(|id| project.patterns.iter().any(|p| p.id == *id))
        .or_else(|| project.patterns.first().map(|p| p.id));
    let track = track.filter(|index| *index < project.tracks.len());
    let clip = clip.filter(|(track, clip)| {
        project
            .tracks
            .get(*track)
            .is_some_and(|row| *clip < row.clips.len())
    });
    (channel, pattern, track, clip)
}

impl DawApp {
    pub(crate) fn clamp_selection(&mut self) {
        let (channel, pattern, track, clip) = clamp_selection_indices(
            &self.project,
            self.selected_channel,
            self.selected_pattern,
            self.selected_track,
            self.selected_clip,
        );
        self.selected_channel = channel;
        self.selected_pattern = pattern;
        self.selected_track = track;
        self.selected_clip = clip;
    }

    pub(crate) fn watch(&mut self) {
        if self.project_path.is_none() || self.editor.as_ref().is_some_and(|e| e.blocks_shortcuts())
        {
            return;
        }
        if self.last_watch.elapsed() < WATCH_INTERVAL {
            return;
        }
        self.last_watch = Instant::now();
        let path = self.project_file();
        // CLI 可能正在同时写 project.json 和多个 MIDI，下一轮再读取完整状态。
        let _lock = match project::ProjectLock::try_acquire(&path) {
            Ok(Some(lock)) => lock,
            Ok(None) => return,
            Err(error) => {
                self.error = Some(error);
                return;
            }
        };
        let current = fingerprint(&path);
        if current != self.project_fingerprint {
            match project::load(&path) {
                Ok(project) => {
                    self.project_fingerprint = current;
                    // 同一路径可能已归属另一 pattern，不能复用旧 id 的解析结果。
                    if self.project.patterns != project.patterns {
                        self.fingerprints.clear();
                    }
                    self.project = project;
                    self.base_project = self.project.clone();
                    // 外部写入的工程是权威来源；旧的工程快照不能安全回退。
                    self.project_history.clear();
                    // 外部 reload 会让进行中的拖拽原点失效。
                    self.playlist.drag = None;
                    if self.renaming_channel.is_some_and(|id| {
                        !self.project.channels.iter().any(|channel| channel.id == id)
                    }) {
                        self.renaming_channel = None;
                        self.rename_buffer.clear();
                        self.rename_needs_focus = false;
                    }
                    self.error = None;
                    self.rebuild_after_project_change();
                }
                Err(err) => self.error = Some(err),
            }
            return;
        }
        let changed = self.load_patterns();
        if !changed.is_empty() {
            self.apply_schedule();
            self.sync_editor_from_changed(&changed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::clamp_selection_indices;
    use mihray::project::{Clip, Project, Track};

    fn project_fixture() -> Project {
        let mut project = Project::default();
        project.channels.push(Default::default());
        project.patterns.push(mihray::project::Pattern {
            id: 5,
            name: "P".to_owned(),
            file: "midi/p.mid".to_owned(),
        });
        let mut track = Track::default();
        track.clips.push(Clip::default());
        project.tracks.push(track);
        project
    }

    #[test]
    fn clamp_selection_drops_dangling_indices() {
        let project = project_fixture();
        assert_eq!(
            clamp_selection_indices(&project, Some(3), Some(99), Some(4), Some((0, 9))),
            (None, Some(5), None, None)
        );
    }

    #[test]
    fn clamp_selection_preserves_valid_indices() {
        let project = project_fixture();
        assert_eq!(
            clamp_selection_indices(&project, Some(0), Some(5), Some(0), Some((0, 0))),
            (Some(0), Some(5), Some(0), Some((0, 0)))
        );
    }
}
