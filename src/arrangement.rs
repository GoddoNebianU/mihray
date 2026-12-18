//! Pure arrangement logic: clip windows, per-channel articulations, audibility and
//! the flattened playback schedule. Nothing here touches audio or the filesystem.

use std::collections::HashMap;

use crate::midi::{NoteEvent, ParsedMidi};
use crate::project::{Channel, Clip, Project, Track};

/// One scheduled event on the absolute project timeline.
#[derive(Debug, Clone, PartialEq)]
pub struct ScheduledEvent {
    /// Absolute time in seconds, derived from project BPM.
    pub time: f64,
    /// MIDI channel 0..=15 the event is dispatched on.
    pub channel: u8,
    pub event: NoteEvent,
}

fn finite_nonneg(value: f64) -> f64 {
    if value.is_finite() {
        value.max(0.0)
    } else {
        0.0
    }
}

fn transport_bpm(bpm: f64) -> f64 {
    if bpm.is_finite() && bpm > 0.0 {
        bpm
    } else {
        crate::project::DEFAULT_BPM
    }
}

/// The audible window of a clip inside its pattern, in pattern beats.
///
/// Returns `(offset, end)`. An explicit `length` is authoritative: `offset` is
/// only made finite and non-negative, `end = offset + length`, and the window
/// may extend past the pattern's natural end (a silent tail) or cover an empty
/// pattern. With no explicit length (`None`), `offset` is clamped to
/// `[0, pattern_len]` and `end` is the pattern's natural end. A window is
/// returned only when `end` is finite and greater than `offset`.
pub fn clip_window(clip: &Clip, pattern_len_beats: f64) -> Option<(f64, f64)> {
    let pattern_len = finite_nonneg(pattern_len_beats);
    let (offset, end) = match clip.length {
        Some(length) => {
            let offset = finite_nonneg(clip.offset);
            (offset, offset + finite_nonneg(length))
        }
        None => {
            let offset = finite_nonneg(clip.offset).min(pattern_len);
            (offset, pattern_len)
        }
    };
    if end.is_finite() && end > offset {
        Some((offset, end))
    } else {
        None
    }
}

/// Whether a MIDI channel is audible: not muted, and respecting channel solo.
pub fn channel_audible(channels: &[Channel], midi_channel: u8) -> bool {
    let Some(channel) = channels
        .iter()
        .find(|channel| channel.midi_channel == midi_channel)
    else {
        return false;
    };
    let any_solo = channels.iter().any(|channel| channel.solo);
    !channel.muted && (!any_solo || channel.solo)
}

fn lane_audible(tracks: &[Track], track: &Track) -> bool {
    let any_solo = tracks.iter().any(|candidate| candidate.solo);
    !track.muted && (!any_solo || track.solo)
}

fn event_priority(event: &NoteEvent) -> u8 {
    match event {
        NoteEvent::NoteOff { .. } => 0,
        NoteEvent::ControlChange { .. } => 1,
        NoteEvent::NoteOn { .. } => 2,
    }
}

fn event_key(event: &NoteEvent) -> u8 {
    match event {
        NoteEvent::NoteOn { key, .. } | NoteEvent::NoteOff { key } => *key,
        NoteEvent::ControlChange { controller, .. } => *controller,
    }
}

/// Flatten the project into an absolute-time event list.
///
/// A lane plays when `!track.muted && (!any_lane_solo || track.solo)`. Within an
/// audible lane, an unmuted clip contributes its pattern window; each note is
/// shortened by its channel's articulation gate.
pub fn build_schedule(
    project: &Project,
    patterns: &HashMap<u32, ParsedMidi>,
    bpm: f64,
) -> Vec<ScheduledEvent> {
    let seconds_per_beat = 60.0 / transport_bpm(bpm);
    let mut events = Vec::new();

    let mut channel_index: [Option<usize>; 16] = [None; 16];
    for (index, channel) in project.channels.iter().enumerate() {
        let slot = channel.midi_channel as usize;
        if slot < 16 && channel_index[slot].is_none() {
            channel_index[slot] = Some(index);
        }
    }
    let any_channel_solo = project.channels.iter().any(|channel| channel.solo);
    let mut audible = [false; 16];
    for (midi_channel, slot) in channel_index.iter().enumerate() {
        if let Some(index) = slot {
            let channel = &project.channels[*index];
            audible[midi_channel] = !channel.muted && (!any_channel_solo || channel.solo);
        }
    }

    for track in &project.tracks {
        if !lane_audible(&project.tracks, track) {
            continue;
        }
        for clip in &track.clips {
            if clip.muted {
                continue;
            }
            let Some(pattern) = patterns.get(&clip.pattern) else {
                continue;
            };
            let Some((offset, end)) = clip_window(clip, pattern.duration_beats) else {
                continue;
            };
            let clip_start = finite_nonneg(clip.start);

            for note in &pattern.notes {
                if !note.start.is_finite() || note.start < offset || note.start >= end {
                    continue;
                }
                let slot = note.channel as usize;
                if slot >= 16 || !audible[slot] {
                    continue;
                }
                let note_end = note.end();
                if !note_end.is_finite() {
                    continue;
                }
                let audible_len = note_end.min(end) - note.start;
                if audible_len <= 0.0 || !audible_len.is_finite() {
                    continue;
                }
                let gate = channel_index[slot]
                    .and_then(|index| project.channels.get(index))
                    .map(|channel| channel.articulation.gate())
                    .unwrap_or(1.0);
                let gated = audible_len * gate;
                if gated <= 0.0 || !gated.is_finite() {
                    continue;
                }
                let on_beat = clip_start + note.start - offset;
                let off_beat = on_beat + gated;
                events.push(ScheduledEvent {
                    time: on_beat * seconds_per_beat,
                    channel: note.channel,
                    event: NoteEvent::NoteOn {
                        key: note.key.min(127),
                        velocity: note.velocity.clamp(1, 127),
                    },
                });
                events.push(ScheduledEvent {
                    time: off_beat * seconds_per_beat,
                    channel: note.channel,
                    event: NoteEvent::NoteOff {
                        key: note.key.min(127),
                    },
                });
            }

            for timed in &pattern.events {
                if !timed.beat.is_finite() || timed.beat < offset || timed.beat >= end {
                    continue;
                }
                let slot = timed.channel as usize;
                if slot >= 16 || !audible[slot] {
                    continue;
                }
                if let NoteEvent::ControlChange { controller, value } = timed.event {
                    // CC7 is channel volume, owned by project channel settings.
                    if controller == 7 {
                        continue;
                    }
                    let beat = clip_start + timed.beat - offset;
                    events.push(ScheduledEvent {
                        time: beat * seconds_per_beat,
                        channel: timed.channel,
                        event: NoteEvent::ControlChange { controller, value },
                    });
                }
            }
        }
    }

    events.sort_by(|left, right| {
        left.time
            .total_cmp(&right.time)
            .then_with(|| event_priority(&left.event).cmp(&event_priority(&right.event)))
            .then_with(|| left.channel.cmp(&right.channel))
            .then_with(|| event_key(&left.event).cmp(&event_key(&right.event)))
    });
    events
}

/// Timeline length in beats: the furthest clip window end, including the silent
/// tail of an explicit clip length.
pub fn timeline_end_beats(
    project: &Project,
    patterns: &HashMap<u32, ParsedMidi>,
) -> f64 {
    let mut end = 0.0f64;
    for track in &project.tracks {
        for clip in &track.clips {
            let Some(pattern) = patterns.get(&clip.pattern) else {
                continue;
            };
            let Some((offset, window_end)) = clip_window(clip, pattern.duration_beats) else {
                continue;
            };
            let candidate = finite_nonneg(clip.start) + (window_end - offset);
            if candidate.is_finite() {
                end = end.max(candidate);
            }
        }
    }
    end
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::midi::{MidiNote, TimedEvent};
    use crate::project::Articulation;

    fn channel(id: u32, midi_channel: u8, articulation: Articulation) -> Channel {
        Channel {
            id,
            name: format!("C{id}"),
            midi_channel,
            articulation,
            ..Channel::default()
        }
    }

    fn note(channel: u8, key: u8, start: f64, length: f64) -> MidiNote {
        MidiNote {
            channel,
            key,
            velocity: 100,
            start,
            length,
        }
    }

    fn clip(pattern: u32, start: f64, offset: f64, length: Option<f64>) -> Clip {
        Clip {
            pattern,
            start,
            length,
            offset,
            muted: false,
        }
    }

    fn lane(id: u32, name: &str, channel_id: u32, clips: Vec<Clip>) -> Track {
        Track {
            id,
            name: name.to_owned(),
            linked_channel: Some(channel_id),
            clips,
            ..Track::default()
        }
    }

    fn parsed(notes: Vec<MidiNote>, duration_beats: f64) -> ParsedMidi {
        let mut midi = ParsedMidi::default();
        midi.notes = notes;
        midi.duration_beats = duration_beats;
        midi
    }

    fn single_pattern(notes: Vec<MidiNote>, duration_beats: f64) -> HashMap<u32, ParsedMidi> {
        let mut map = HashMap::new();
        map.insert(0, parsed(notes, duration_beats));
        map
    }

    fn note_off_times(events: &[ScheduledEvent]) -> Vec<(u8, u8, f64)> {
        events
            .iter()
            .filter_map(|scheduled| match scheduled.event {
                NoteEvent::NoteOff { key } => {
                    Some((scheduled.channel, key, scheduled.time))
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn clip_window_clamps_and_truncates() {
        assert_eq!(clip_window(&clip(0, 0.0, 1.0, Some(2.0)), 4.0), Some((1.0, 3.0)));
        assert_eq!(clip_window(&clip(0, 0.0, 1.0, None), 4.0), Some((1.0, 4.0)));
        assert_eq!(clip_window(&clip(0, 0.0, 9.0, None), 4.0), None);
        assert_eq!(clip_window(&clip(0, 0.0, -2.0, Some(10.0)), 4.0), Some((0.0, 10.0)));
        assert_eq!(clip_window(&clip(0, 0.0, 1.0, Some(0.0)), 4.0), None);
        assert_eq!(clip_window(&clip(0, 0.0, 0.0, None), 0.0), None);
    }

    #[test]
    fn explicit_length_beyond_pattern_and_empty_pattern() {
        assert_eq!(clip_window(&clip(0, 0.0, 0.0, Some(8.0)), 0.0), Some((0.0, 8.0)));
        assert_eq!(clip_window(&clip(0, 0.0, 1.0, Some(6.0)), 4.0), Some((1.0, 7.0)));
    }

    #[test]
    fn clip_window_rejects_invalid_length() {
        assert_eq!(clip_window(&clip(0, 0.0, 0.0, Some(f64::NAN)), 4.0), None);
        assert_eq!(clip_window(&clip(0, 0.0, 0.0, Some(f64::INFINITY)), 4.0), None);
        assert_eq!(clip_window(&clip(0, 0.0, 0.0, Some(-3.0)), 4.0), None);
    }

    #[test]
    fn gating_shortens_note_off() {
        let project = Project {
            channels: vec![channel(0, 0, Articulation::Sustain)],
            tracks: vec![lane(0, "L", 0, vec![clip(0, 0.0, 0.0, None)])],
            ..Project::default()
        };
        let patterns = single_pattern(vec![note(0, 60, 0.0, 1.0)], 4.0);
        let sustain = build_schedule(&project, &patterns, 120.0);
        assert_eq!(note_off_times(&sustain), vec![(0, 60, 0.5)]);

        let project = Project {
            channels: vec![channel(0, 0, Articulation::Staccato)],
            tracks: vec![lane(0, "L", 0, vec![clip(0, 0.0, 0.0, None)])],
            ..Project::default()
        };
        let staccato = build_schedule(&project, &patterns, 120.0);
        assert_eq!(note_off_times(&staccato), vec![(0, 60, 0.25)]);
    }

    #[test]
    fn muted_lane_clip_or_channel_contributes_nothing() {
        let base = Project {
            channels: vec![channel(0, 0, Articulation::Sustain)],
            tracks: vec![lane(0, "L", 0, vec![clip(0, 0.0, 0.0, None)])],
            ..Project::default()
        };
        let patterns = single_pattern(vec![note(0, 60, 0.0, 1.0)], 4.0);
        assert_eq!(build_schedule(&base, &patterns, 120.0).len(), 2);

        let mut muted_lane = base.clone();
        muted_lane.tracks[0].muted = true;
        assert!(build_schedule(&muted_lane, &patterns, 120.0).is_empty());

        let mut muted_clip = base.clone();
        muted_clip.tracks[0].clips[0].muted = true;
        assert!(build_schedule(&muted_clip, &patterns, 120.0).is_empty());

        let mut muted_channel = base.clone();
        muted_channel.channels[0].muted = true;
        assert!(build_schedule(&muted_channel, &patterns, 120.0).is_empty());
    }

    #[test]
    fn solo_respects_lanes_and_channels() {
        let mut patterns = HashMap::new();
        patterns.insert(0, parsed(vec![note(0, 60, 0.0, 1.0)], 4.0));
        patterns.insert(1, parsed(vec![note(1, 62, 0.0, 1.0)], 4.0));
        let mut project = Project {
            channels: vec![
                channel(0, 0, Articulation::Sustain),
                channel(1, 1, Articulation::Sustain),
            ],
            tracks: vec![
                lane(0, "A", 0, vec![clip(0, 0.0, 0.0, None)]),
                lane(1, "B", 1, vec![clip(1, 0.0, 0.0, None)]),
            ],
            ..Project::default()
        };
        project.tracks[0].solo = true;
        let events = build_schedule(&project, &patterns, 120.0);
        assert_eq!(events.len(), 2);
        assert!(events.iter().all(|scheduled| scheduled.channel == 0));

        project.tracks[0].solo = false;
        project.channels[1].solo = true;
        let events = build_schedule(&project, &patterns, 120.0);
        assert_eq!(events.len(), 2);
        assert!(events.iter().all(|scheduled| scheduled.channel == 1));
    }

    #[test]
    fn orphan_channel_notes_are_ignored() {
        let project = Project {
            channels: vec![channel(0, 0, Articulation::Sustain)],
            tracks: vec![lane(0, "L", 0, vec![clip(0, 0.0, 0.0, None)])],
            ..Project::default()
        };
        let patterns = single_pattern(vec![note(5, 60, 0.0, 1.0)], 4.0);
        assert!(build_schedule(&project, &patterns, 120.0).is_empty());
    }

    #[test]
    fn shared_pattern_plays_once_per_clip() {
        let project = Project {
            channels: vec![channel(0, 0, Articulation::Sustain)],
            tracks: vec![lane(
                0,
                "L",
                0,
                vec![clip(0, 0.0, 0.0, None), clip(0, 4.0, 0.0, None)],
            )],
            ..Project::default()
        };
        let patterns = single_pattern(vec![note(0, 60, 0.0, 1.0)], 4.0);
        let events = build_schedule(&project, &patterns, 120.0);
        assert_eq!(events.len(), 4);
        let onsets: Vec<f64> = events
            .iter()
            .filter(|scheduled| matches!(scheduled.event, NoteEvent::NoteOn { .. }))
            .map(|scheduled| scheduled.time)
            .collect();
        assert_eq!(onsets, vec![0.0, 2.0]);
    }

    #[test]
    fn timeline_end_uses_clip_windows() {
        let patterns = single_pattern(vec![note(0, 60, 0.0, 1.0)], 4.0);
        let project = Project {
            channels: vec![channel(0, 0, Articulation::Sustain)],
            tracks: vec![lane(0, "L", 0, vec![clip(0, 1.0, 1.0, Some(1.0))])],
            ..Project::default()
        };
        assert!((timeline_end_beats(&project, &patterns) - 2.0).abs() < 1e-9);

        let project = Project {
            channels: vec![channel(0, 0, Articulation::Sustain)],
            tracks: vec![lane(0, "L", 0, vec![clip(0, 1.0, 1.0, None)])],
            ..Project::default()
        };
        assert!((timeline_end_beats(&project, &patterns) - 4.0).abs() < 1e-9);
    }

    #[test]
    fn timeline_end_counts_explicit_silent_tail() {
        let empty = single_pattern(Vec::new(), 0.0);
        let project = Project {
            channels: vec![channel(0, 0, Articulation::Sustain)],
            tracks: vec![lane(0, "L", 0, vec![clip(0, 0.0, 0.0, Some(8.0))])],
            ..Project::default()
        };
        assert!((timeline_end_beats(&project, &empty) - 8.0).abs() < 1e-9);

        let project = Project {
            channels: vec![channel(0, 0, Articulation::Sustain)],
            tracks: vec![lane(0, "L", 0, vec![clip(0, 20.0, 0.0, Some(100.0))])],
            ..Project::default()
        };
        assert!((timeline_end_beats(&project, &empty) - 120.0).abs() < 1e-9);
    }

    #[test]
    fn control_change_passthrough_drops_cc7() {
        let mut midi = parsed(vec![note(0, 60, 0.0, 1.0)], 4.0);
        midi.events.push(TimedEvent {
            time: 0.0,
            beat: 1.0,
            channel: 0,
            event: NoteEvent::ControlChange {
                controller: 7,
                value: 100,
            },
        });
        midi.events.push(TimedEvent {
            time: 0.0,
            beat: 2.0,
            channel: 0,
            event: NoteEvent::ControlChange {
                controller: 10,
                value: 64,
            },
        });
        let mut patterns = HashMap::new();
        patterns.insert(0, midi);
        let project = Project {
            channels: vec![channel(0, 0, Articulation::Sustain)],
            tracks: vec![lane(0, "L", 0, vec![clip(0, 0.0, 0.0, None)])],
            ..Project::default()
        };
        let events = build_schedule(&project, &patterns, 120.0);
        let ccs: Vec<(u8, u8)> = events
            .iter()
            .filter_map(|scheduled| match scheduled.event {
                NoteEvent::ControlChange { controller, value } => {
                    Some((controller, value))
                }
                _ => None,
            })
            .collect();
        assert_eq!(ccs, vec![(10, 64)]);
    }
}
