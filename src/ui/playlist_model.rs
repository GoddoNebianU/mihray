use super::playlist_geometry::effective_len;
use crate::DawApp;
use mihray::project::Clip;

pub struct ClipRow {
    pub index: usize,
    pub clip: Clip,
    pub len: f64,
}

pub struct RowData {
    pub index: usize,
    pub id: u32,
    pub name: String,
    pub muted: bool,
    pub solo: bool,
    pub linked_channel: Option<u32>,
    pub clips: Vec<ClipRow>,
}

pub fn build_rows(app: &DawApp) -> Vec<RowData> {
    app.project
        .tracks
        .iter()
        .enumerate()
        .map(|(index, track)| RowData {
            index,
            id: track.id,
            name: track.name.clone(),
            muted: track.muted,
            solo: track.solo,
            linked_channel: track.linked_channel,
            clips: track
                .clips
                .iter()
                .enumerate()
                .map(|(clip_index, clip)| {
                    let pattern_len = app
                        .patterns
                        .get(&clip.pattern)
                        .map(|parsed| parsed.duration_beats)
                        .unwrap_or(0.0);
                    ClipRow {
                        index: clip_index,
                        clip: clip.clone(),
                        len: effective_len(clip, pattern_len),
                    }
                })
                .collect(),
        })
        .collect()
}
