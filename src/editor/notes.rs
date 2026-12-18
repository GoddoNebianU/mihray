//! 不依赖界面状态的音符编辑与吸附运算。
use mihray::midi::MidiNote;
use std::collections::BTreeMap;

/// 切开时丢弃的碎屑阈值（拍），1/64。
pub(super) const SLIVER: f64 = 1.0 / 64.0;

pub(super) fn snap_floor(value: f64, step: f64) -> f64 {
    if step <= 0.0 || !step.is_finite() {
        value.max(0.0)
    } else {
        ((value / step).floor() * step).max(0.0)
    }
}

pub(super) fn snap_ceil(value: f64, step: f64) -> f64 {
    if step <= 0.0 || !step.is_finite() {
        value.max(0.0)
    } else {
        ((value / step).ceil() * step).max(0.0)
    }
}

pub(super) fn snap_round(value: f64, step: f64) -> f64 {
    if step <= 0.0 || !step.is_finite() {
        value.max(0.0)
    } else {
        ((value / step).round() * step).max(0.0)
    }
}

/// 吸附一个“位移量”，允许负值（向左移动/缩短）。
pub(super) fn snap_delta_round(value: f64, step: f64) -> f64 {
    if step <= 0.0 || !step.is_finite() {
        value
    } else {
        (value / step).round() * step
    }
}

pub(super) fn selection_mask(len: usize, selection: &[usize]) -> Vec<bool> {
    let mut mask = vec![false; len];
    for index in selection {
        if let Some(slot) = mask.get_mut(*index) {
            *slot = true;
        }
    }
    mask
}

// ---- 纯函数：切开/合并/量化/等分 ------------------------------------------

pub(super) fn slice_note(note: &MidiNote, cut: f64) -> Option<(MidiNote, MidiNote)> {
    if !cut.is_finite() || cut <= note.start || cut >= note.end() {
        return None;
    }
    let left = cut - note.start;
    let right = note.end() - cut;
    if left < SLIVER || right < SLIVER {
        return None;
    }
    Some((
        MidiNote {
            channel: note.channel,
            key: note.key,
            velocity: note.velocity,
            start: note.start,
            length: left,
        },
        MidiNote {
            channel: note.channel,
            key: note.key,
            velocity: note.velocity,
            start: cut,
            length: right,
        },
    ))
}

pub(super) fn slice_notes(notes: &mut Vec<MidiNote>, cut: f64) -> bool {
    let mut changed = false;
    let mut rebuilt = Vec::with_capacity(notes.len() + 2);
    for note in notes.iter() {
        match slice_note(note, cut) {
            Some((left, right)) => {
                rebuilt.push(left);
                rebuilt.push(right);
                changed = true;
            }
            None => rebuilt.push(note.clone()),
        }
    }
    if changed {
        *notes = rebuilt;
    }
    changed
}

pub(super) fn glue_notes(notes: &mut Vec<MidiNote>, selection: &[usize]) -> bool {
    let selected = selection_mask(notes.len(), selection);
    let mut groups: BTreeMap<(u8, u8), Vec<usize>> = BTreeMap::new();
    for (index, note) in notes.iter().enumerate() {
        if selected.get(index).copied().unwrap_or(false) {
            groups
                .entry((note.channel, note.key))
                .or_default()
                .push(index);
        }
    }

    let mut runs: Vec<((u8, u8), Vec<usize>)> = Vec::new();
    for (key, mut indices) in groups {
        indices.sort_by(|a, b| {
            let Some(note_a) = notes.get(*a) else {
                return std::cmp::Ordering::Equal;
            };
            let Some(note_b) = notes.get(*b) else {
                return std::cmp::Ordering::Equal;
            };
            note_a
                .start
                .total_cmp(&note_b.start)
                .then(note_a.end().total_cmp(&note_b.end()))
        });
        let mut run: Vec<usize> = Vec::new();
        let mut run_end = 0.0;
        for index in indices {
            let Some(note) = notes.get(index) else {
                continue;
            };
            if run.is_empty() {
                run_end = note.end();
                run.push(index);
            } else if note.start <= run_end + 1e-6 {
                run_end = run_end.max(note.end());
                run.push(index);
            } else {
                if run.len() > 1 {
                    runs.push((key, std::mem::take(&mut run)));
                } else {
                    run.clear();
                }
                run_end = note.end();
                run.push(index);
            }
        }
        if run.len() > 1 {
            runs.push((key, run));
        }
    }

    if runs.is_empty() {
        return false;
    }

    let mut remove = vec![false; notes.len()];
    let mut merged = Vec::new();
    for (key, indices) in &runs {
        let Some(first) = indices.first().and_then(|index| notes.get(*index)) else {
            continue;
        };
        let velocity = first.velocity;
        let channel = first.channel;
        let mut start = f64::INFINITY;
        let mut end = f64::NEG_INFINITY;
        for index in indices {
            if let Some(note) = notes.get(*index) {
                start = start.min(note.start);
                end = end.max(note.end());
                if let Some(slot) = remove.get_mut(*index) {
                    *slot = true;
                }
            }
        }
        if start.is_finite() && end.is_finite() && end > start {
            merged.push(MidiNote {
                channel,
                key: key.1,
                velocity,
                start,
                length: (end - start).max(SLIVER),
            });
        }
    }

    let mut rebuilt = Vec::with_capacity(notes.len());
    for (index, note) in notes.iter().enumerate() {
        if !remove.get(index).copied().unwrap_or(false) {
            rebuilt.push(note.clone());
        }
    }
    rebuilt.extend(merged);
    *notes = rebuilt;
    true
}

pub(super) fn quantize_notes(notes: &mut [MidiNote], selection: &[usize], step: f64) -> bool {
    if step <= 0.0 || !step.is_finite() {
        return false;
    }
    let mask = selection_mask(notes.len(), selection);
    let mut changed = false;
    for (index, note) in notes.iter_mut().enumerate() {
        if !mask.get(index).copied().unwrap_or(false) {
            continue;
        }
        let start = snap_round(note.start, step);
        let mut end = snap_round(note.end(), step);
        if end <= start {
            end = start + step;
        }
        if (start - note.start).abs() > 1e-9 || (end - note.end()).abs() > 1e-9 {
            note.start = start;
            note.length = end - start;
            changed = true;
        }
    }
    changed
}

pub(super) fn chop_notes(notes: &mut Vec<MidiNote>, selection: &[usize], step: f64) -> bool {
    if step <= 0.0 || !step.is_finite() {
        return false;
    }
    let mask = if selection.is_empty() {
        vec![true; notes.len()]
    } else {
        selection_mask(notes.len(), selection)
    };

    let mut rebuilt = Vec::with_capacity(notes.len() + 4);
    let mut changed = false;
    for (index, note) in notes.iter().enumerate() {
        if !mask.get(index).copied().unwrap_or(false) {
            rebuilt.push(note.clone());
            continue;
        }
        let mut cuts = Vec::new();
        let mut start = note.start;
        let first = (note.start / step).floor() as i64 + 1;
        let mut k = first;
        let mut guard = 0;
        loop {
            let cut = k as f64 * step;
            if cut >= note.end() - 1e-9 || guard > 4096 {
                break;
            }
            if cut > note.start + 1e-9 && cut - start >= SLIVER && note.end() - cut >= SLIVER {
                cuts.push(cut);
                start = cut;
            }
            k += 1;
            guard += 1;
        }
        if cuts.is_empty() {
            rebuilt.push(note.clone());
            continue;
        }
        changed = true;
        let mut segment_start = note.start;
        for cut in cuts {
            rebuilt.push(MidiNote {
                channel: note.channel,
                key: note.key,
                velocity: note.velocity,
                start: segment_start,
                length: cut - segment_start,
            });
            segment_start = cut;
        }
        rebuilt.push(MidiNote {
            channel: note.channel,
            key: note.key,
            velocity: note.velocity,
            start: segment_start,
            length: note.end() - segment_start,
        });
    }

    if changed {
        *notes = rebuilt;
    }
    changed
}
