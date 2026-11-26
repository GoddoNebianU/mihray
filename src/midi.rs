use midly::{
    num::{u15, u24, u28},
    Format, Header, MetaMessage, MidiMessage, Smf, Timing, TrackEvent, TrackEventKind,
};
use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::Path;

const DEFAULT_BPM: f64 = 120.0;
const DEFAULT_PPQ: u16 = 480;
const MAX_DELTA: u64 = 0x0FFF_FFFF;

#[derive(Debug, Clone, PartialEq)]
pub enum NoteEvent {
    NoteOn { key: u8, velocity: u8 },
    NoteOff { key: u8 },
    /// CC7（音量）留给通道音量控制，其余 CC 透传。
    ControlChange { controller: u8, value: u8 },
}

#[derive(Debug, Clone, PartialEq)]
pub struct TimedEvent {
    /// 文件自身 tempo 下的秒时间，仅用于文件 tempo 元数据。
    pub time: f64,
    /// 拍时间（四分音符为一拍），播放/渲染调度的唯一时间依据。
    pub beat: f64,
    /// 事件所属 MIDI 通道 0..=15。
    pub channel: u8,
    pub event: NoteEvent,
}

/// 钢琴卷帘编辑使用的音符。`start`/`length` 以四分音符为一拍。
#[derive(Debug, Clone, PartialEq)]
pub struct MidiNote {
    pub channel: u8,
    pub key: u8,
    pub velocity: u8,
    pub start: f64,
    pub length: f64,
}

impl MidiNote {
    pub fn end(&self) -> f64 {
        self.start + self.length
    }
}

#[derive(Debug, Clone)]
pub struct ParsedMidi {
    /// 文件自身 tempo 下的时间轴事件（秒 + 拍）。
    pub events: Vec<TimedEvent>,
    /// 最后一个事件在文件 tempo 下的秒时间，仅作为文件 tempo 元数据。
    pub duration: f64,
    /// 最后一个事件的拍时间（四分音符为一拍），供工程 tempo 调度使用。
    pub duration_beats: f64,
    /// 给钢琴卷帘使用的音符（拍）。
    pub notes: Vec<MidiNote>,
    /// 文件开头的速度，用于拍与秒互转。
    pub bpm: f64,
    /// 每四分音符的 tick 数；SMPTE 时间格式使用 480 的近似值。
    pub ppq: u16,
}

impl Default for ParsedMidi {
    fn default() -> Self {
        Self {
            events: Vec::new(),
            duration: 0.0,
            duration_beats: 0.0,
            notes: Vec::new(),
            bpm: DEFAULT_BPM,
            ppq: DEFAULT_PPQ,
        }
    }
}

impl ParsedMidi {
    pub fn from_notes(notes: Vec<MidiNote>, bpm: f64, ppq: u16) -> Self {
        let events = events_from_notes(&notes, bpm);
        let duration = notes_duration(&notes, bpm);
        let duration_beats = notes_duration_beats(&notes);
        Self {
            events,
            duration,
            duration_beats,
            notes,
            bpm,
            ppq,
        }
    }
}

pub fn parse_file(path: &Path) -> Result<ParsedMidi, String> {
    let bytes = std::fs::read(path)
        .map_err(|e| format!("读取 MIDI {} 失败: {e}", path.display()))?;
    parse_bytes(&bytes).map_err(|e| format!("解析 MIDI {} 失败: {e}", path.display()))
}

pub fn parse_bytes(bytes: &[u8]) -> Result<ParsedMidi, String> {
    let smf = Smf::parse(bytes).map_err(|e| e.to_string())?;

    let mut tempo_changes = Vec::new();
    for track in &smf.tracks {
        let mut tick = 0u64;
        for event in track {
            tick += event.delta.as_int() as u64;
            if let TrackEventKind::Meta(MetaMessage::Tempo(tempo)) = event.kind {
                tempo_changes.push((tick, tempo.as_int()));
            }
        }
    }
    tempo_changes.sort_by_key(|(tick, _)| *tick);

    let ppq = match smf.header.timing {
        Timing::Metrical(tpq) => tpq.as_int().max(1),
        Timing::Timecode(_, _) => DEFAULT_PPQ,
    };
    let bpm = tempo_changes
        .first()
        .map(|(_, tempo)| 60_000_000.0 / *tempo as f64)
        .filter(|bpm| bpm.is_finite() && *bpm > 0.0)
        .unwrap_or(DEFAULT_BPM);

    let time_at = |tick: u64| -> f64 {
        match smf.header.timing {
            Timing::Metrical(tpq) => {
                let tpq = tpq.as_int() as u64;
                if tpq == 0 {
                    return 0.0;
                }
                let mut seconds = 0.0;
                let mut prev_tick = 0u64;
                let mut tempo = 500_000u32;
                for &(change_tick, change_tempo) in &tempo_changes {
                    if change_tick > tick {
                        break;
                    }
                    seconds += (change_tick - prev_tick) as f64 / tpq as f64
                        * tempo as f64
                        / 1_000_000.0;
                    prev_tick = change_tick;
                    tempo = change_tempo;
                }
                seconds += (tick - prev_tick) as f64 / tpq as f64 * tempo as f64 / 1_000_000.0;
                seconds
            }
            Timing::Timecode(fps, ticks_per_frame) => {
                let fps = match fps {
                    midly::Fps::Fps24 => 24.0,
                    midly::Fps::Fps25 => 25.0,
                    midly::Fps::Fps29 => 30.0 / 1.001,
                    midly::Fps::Fps30 => 30.0,
                };
                let ticks_per_second = fps * ticks_per_frame as f64;
                if ticks_per_second == 0.0 {
                    0.0
                } else {
                    tick as f64 / ticks_per_second
                }
            }
        }
    };

    let beat_at = |tick: u64| -> f64 {
        if let Timing::Metrical(_) = smf.header.timing {
            tick as f64 / ppq as f64
        } else {
            time_at(tick) * bpm / 60.0
        }
    };

    let mut events = Vec::new();
    let mut notes = Vec::new();
    let mut duration: f64 = 0.0;

    for track in &smf.tracks {
        let mut tick = 0u64;
        let mut active: HashMap<(u8, u8), VecDeque<(u64, u8)>> = HashMap::new();

        for event in track {
            tick += event.delta.as_int() as u64;
            if let TrackEventKind::Midi { channel, message } = event.kind {
                let channel = channel.as_int();
                match message {
                    MidiMessage::NoteOn { key, vel } => {
                        let key = key.as_int();
                        let velocity = vel.as_int();
                        let time = time_at(tick);
                        let beat = beat_at(tick);
                        duration = duration.max(time);
                        if velocity == 0 {
                            close_note(
                                &mut active,
                                &mut notes,
                                channel,
                                key,
                                tick,
                                &beat_at,
                                ppq,
                            );
                            events.push(TimedEvent {
                                time,
                                beat,
                                channel,
                                event: NoteEvent::NoteOff { key },
                            });
                        } else {
                            active
                                .entry((channel, key))
                                .or_default()
                                .push_back((tick, velocity));
                            events.push(TimedEvent {
                                time,
                                beat,
                                channel,
                                event: NoteEvent::NoteOn { key, velocity },
                            });
                        }
                    }
                    MidiMessage::NoteOff { key, .. } => {
                        let key = key.as_int();
                        close_note(
                            &mut active,
                            &mut notes,
                            channel,
                            key,
                            tick,
                            &beat_at,
                            ppq,
                        );
                        let time = time_at(tick);
                        let beat = beat_at(tick);
                        duration = duration.max(time);
                        events.push(TimedEvent {
                            time,
                            beat,
                            channel,
                            event: NoteEvent::NoteOff { key },
                        });
                    }
                    MidiMessage::Controller { controller, value }
                        if controller.as_int() != 7 =>
                    {
                        let time = time_at(tick);
                        let beat = beat_at(tick);
                        duration = duration.max(time);
                        events.push(TimedEvent {
                            time,
                            beat,
                            channel,
                            event: NoteEvent::ControlChange {
                                controller: controller.as_int(),
                                value: value.as_int(),
                            },
                        });
                    }
                    _ => {}
                }
            }
        }

        let end_tick = tick;
        for ((channel, key), queue) in active {
            for (start_tick, velocity) in queue {
                notes.push(MidiNote {
                    channel,
                    key,
                    velocity,
                    start: beat_at(start_tick),
                    length: (beat_at(end_tick) - beat_at(start_tick))
                        .max(1.0 / ppq as f64),
                });
            }
        }
        duration = duration.max(time_at(end_tick));
    }

    events.sort_by(|a, b| {
        a.time
            .total_cmp(&b.time)
            .then_with(|| event_priority(&a.event).cmp(&event_priority(&b.event)))
            .then_with(|| a.channel.cmp(&b.channel))
            .then_with(|| event_key(&a.event).cmp(&event_key(&b.event)))
    });
    notes.sort_by(|a, b| {
        a.start
            .total_cmp(&b.start)
            .then_with(|| a.channel.cmp(&b.channel))
            .then_with(|| a.key.cmp(&b.key))
            .then_with(|| a.length.total_cmp(&b.length))
    });
    let duration_beats = events
        .iter()
        .map(|event| event.beat)
        .chain(notes.iter().map(MidiNote::end))
        .fold(0.0, f64::max);

    Ok(ParsedMidi {
        events,
        duration,
        duration_beats,
        notes,
        bpm,
        ppq,
    })
}

fn event_key(event: &NoteEvent) -> u8 {
    match event {
        NoteEvent::NoteOn { key, .. } | NoteEvent::NoteOff { key } => *key,
        NoteEvent::ControlChange { controller, .. } => *controller,
    }
}

fn close_note(
    active: &mut HashMap<(u8, u8), VecDeque<(u64, u8)>>,
    notes: &mut Vec<MidiNote>,
    channel: u8,
    key: u8,
    tick: u64,
    beat_at: &impl Fn(u64) -> f64,
    ppq: u16,
) {
    let id = (channel, key);
    let Some(queue) = active.get_mut(&id) else {
        return;
    };
    let Some((start_tick, velocity)) = queue.pop_front() else {
        return;
    };
    if queue.is_empty() {
        active.remove(&id);
    }
    notes.push(MidiNote {
        channel,
        key,
        velocity,
        start: beat_at(start_tick),
        length: (beat_at(tick) - beat_at(start_tick)).max(1.0 / ppq as f64),
    });
}

fn event_priority(event: &NoteEvent) -> u8 {
    match event {
        NoteEvent::NoteOff { .. } => 0,
        NoteEvent::ControlChange { .. } => 1,
        NoteEvent::NoteOn { .. } => 2,
    }
}

pub fn events_from_notes(notes: &[MidiNote], bpm: f64) -> Vec<TimedEvent> {
    let bpm = if bpm.is_finite() && bpm > 0.0 {
        bpm
    } else {
        DEFAULT_BPM
    };
    let seconds_per_beat = 60.0 / bpm;
    let mut events = Vec::with_capacity(notes.len() * 2);
    for note in notes {
        let channel = note.channel & 0x0F;
        let start_beat = note.start.max(0.0);
        let end_beat = note.end().max(start_beat);
        events.push(TimedEvent {
            time: start_beat * seconds_per_beat,
            beat: start_beat,
            channel,
            event: NoteEvent::NoteOn {
                key: note.key.min(127),
                velocity: note.velocity.clamp(1, 127),
            },
        });
        events.push(TimedEvent {
            time: end_beat * seconds_per_beat,
            beat: end_beat,
            channel,
            event: NoteEvent::NoteOff {
                key: note.key.min(127),
            },
        });
    }
    events.sort_by(|a, b| {
        a.time
            .total_cmp(&b.time)
            .then_with(|| event_priority(&a.event).cmp(&event_priority(&b.event)))
            .then_with(|| a.channel.cmp(&b.channel))
            .then_with(|| event_key(&a.event).cmp(&event_key(&b.event)))
    });
    events
}

pub fn notes_duration(notes: &[MidiNote], bpm: f64) -> f64 {
    let bpm = if bpm.is_finite() && bpm > 0.0 {
        bpm
    } else {
        DEFAULT_BPM
    };
    notes_duration_beats(notes) * 60.0 / bpm
}

pub fn notes_duration_beats(notes: &[MidiNote]) -> f64 {
    notes
        .iter()
        .map(|note| note.end().max(0.0))
        .fold(0.0, f64::max)
}

/// MIDI tempo 元事件使用微秒/四分音符；写入与比较都必须先量化到该单位。
pub fn tempo_usec(bpm: f64) -> u32 {
    let bpm = if bpm.is_finite() && bpm > 0.0 {
        bpm
    } else {
        DEFAULT_BPM
    };
    (60_000_000.0 / bpm)
        .round()
        .clamp(1.0, 0x00FF_FFFF as f64) as u32
}

/// 从量化后的 tempo 元事件还原 BPM（只用于报告文件实际速度）。
pub fn bpm_from_tempo_usec(usec: u32) -> f64 {
    60_000_000.0 / f64::from(usec.max(1))
}

/// 把音符写回标准 MIDI 文件。先写临时文件再原子替换，外部编辑器不会读到半截文件。
///
/// 每个音符使用自己的 MIDI 通道，因此单个 type-0 轨道可以承载多个通道。
pub fn write_notes(
    path: &Path,
    notes: &[MidiNote],
    bpm: f64,
    ppq: u16,
) -> Result<(), String> {
    let bpm = if bpm.is_finite() && bpm > 0.0 {
        bpm
    } else {
        DEFAULT_BPM
    };
    let ppq = ppq.clamp(1, 0x7FFF);

    // (tick, priority, channel, key, end_tick, event)
    let mut items: Vec<(u64, u8, u8, u8, u64, TrackEventKind<'static>)> = Vec::new();
    items.push((
        0,
        3,
        0,
        0,
        0,
        TrackEventKind::Meta(MetaMessage::Tempo(u24::from(tempo_usec(bpm)))),
    ));

    for note in notes {
        let channel = note.channel & 0x0F;
        let key = note.key.min(127);
        let velocity = note.velocity.clamp(1, 127);
        let start = beat_to_tick(note.start.max(0.0), ppq);
        let end = beat_to_tick(note.end().max(note.start), ppq).max(start);
        items.push((
            start,
            1,
            channel,
            key,
            end,
            TrackEventKind::Midi {
                channel: channel.into(),
                message: MidiMessage::NoteOn {
                    key: key.into(),
                    vel: velocity.into(),
                },
            },
        ));
        items.push((
            end,
            0,
            channel,
            key,
            end,
            TrackEventKind::Midi {
                channel: channel.into(),
                message: MidiMessage::NoteOff {
                    key: key.into(),
                    vel: 0.into(),
                },
            },
        ));
    }

    // 规范排序：(start, off-before-on, channel, key, end)。
    items.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| a.1.cmp(&b.1))
            .then_with(|| a.2.cmp(&b.2))
            .then_with(|| a.3.cmp(&b.3))
            .then_with(|| a.4.cmp(&b.4))
    });
    let end_tick = items.last().map(|item| item.0).unwrap_or(0).saturating_add(1);
    items.push((
        end_tick,
        4,
        0,
        0,
        end_tick,
        TrackEventKind::Meta(MetaMessage::EndOfTrack),
    ));

    let mut track = Vec::with_capacity(items.len());
    let mut previous_tick = 0u64;
    for (tick, _, _, _, _, kind) in items {
        let delta = tick.saturating_sub(previous_tick).min(MAX_DELTA);
        track.push(TrackEvent {
            delta: u28::from(delta as u32),
            kind,
        });
        previous_tick = tick;
    }

    let smf = Smf {
        header: Header::new(Format::SingleTrack, Timing::Metrical(u15::from(ppq))),
        tracks: vec![track],
    };
    crate::project::ensure_parent_dir(path)?;
    let file_name = path
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("scene.mid");
    let tmp = path.with_file_name(format!("{file_name}.tmp"));
    smf.save(&tmp)
        .map_err(|e| format!("写入 MIDI {} 失败: {e}", tmp.display()))?;
    fs::rename(&tmp, path)
        .map_err(|e| format!("替换 MIDI {} 失败: {e}", path.display()))?;
    Ok(())
}

fn beat_to_tick(beat: f64, ppq: u16) -> u64 {
    (beat * ppq as f64).round().clamp(0.0, MAX_DELTA as f64) as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    fn smf(tpq: u16, track: &[u8]) -> Vec<u8> {
        let mut bytes = vec![
            b'M', b'T', b'h', b'd', 0, 0, 0, 6, 0, 0, 0, 1, (tpq >> 8) as u8, tpq as u8,
        ];
        bytes.extend_from_slice(b"MTrk");
        let len = track.len() as u32;
        bytes.extend_from_slice(&len.to_be_bytes());
        bytes.extend_from_slice(track);
        bytes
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

    #[test]
    fn applies_tempo_changes_to_note_times() {
        let track = [
            0x00, 0xFF, 0x51, 0x03, 0x07, 0xA1, 0x20, // tick 0: 120 BPM
            0x60, 0xFF, 0x51, 0x03, 0x03, 0xD0, 0x90, // tick 96: 240 BPM
            0x00, 0x90, 0x3C, 0x64, // tick 96: note on
            0x60, 0x80, 0x3C, 0x00, // tick 192: note off
            0x00, 0x90, 0x3E, 0x64, // tick 192: note on
            0x60, 0x80, 0x3E, 0x00, // tick 288: note off
            0x00, 0xFF, 0x2F, 0x00,
        ];
        let parsed = parse_bytes(&smf(96, &track)).unwrap();
        assert_eq!(parsed.events.len(), 4);
        assert!((parsed.events[0].time - 0.5).abs() < 1e-9);
        assert_eq!(
            parsed.events[0].event,
            NoteEvent::NoteOn {
                key: 60,
                velocity: 100
            }
        );
        assert_eq!(parsed.events[0].channel, 0);
        assert!((parsed.events[1].time - 0.75).abs() < 1e-9);
        assert!((parsed.events[2].time - 0.75).abs() < 1e-9);
        assert!((parsed.events[3].time - 1.0).abs() < 1e-9);
        assert!((parsed.events[0].beat - 1.0).abs() < 1e-9);
        assert!((parsed.events[1].beat - 2.0).abs() < 1e-9);
        assert!((parsed.events[3].beat - 3.0).abs() < 1e-9);
        assert!((parsed.duration - 1.0).abs() < 1e-9);
        assert!((parsed.duration_beats - 3.0).abs() < 1e-9);
        assert_eq!(parsed.bpm, 120.0);
        assert_eq!(parsed.ppq, 96);
        assert_eq!(parsed.notes.len(), 2);
        assert!((parsed.notes[0].start - 1.0).abs() < 1e-9);
        assert!((parsed.notes[0].length - 1.0).abs() < 1e-9);
    }

    #[test]
    fn events_from_notes_carry_beat_times() {
        let notes = vec![note(0, 60, 1.5, 0.5)];
        let events = events_from_notes(&notes, 60.0);
        assert_eq!(events[0].beat, 1.5);
        assert_eq!(events[1].beat, 2.0);
        assert!((events[0].time - 1.5).abs() < 1e-9);
        assert!((events[1].time - 2.0).abs() < 1e-9);
        assert!((notes_duration_beats(&notes) - 2.0).abs() < 1e-9);
    }

    #[test]
    fn velocity_zero_is_a_note_off() {
        let track = [
            0x00, 0x90, 0x3C, 0x40, 0x30, 0x90, 0x3C, 0x00, 0x00, 0xFF, 0x2F, 0x00,
        ];
        let parsed = parse_bytes(&smf(96, &track)).unwrap();
        assert_eq!(parsed.events[0].event, NoteEvent::NoteOn { key: 60, velocity: 64 });
        assert_eq!(parsed.events[1].event, NoteEvent::NoteOff { key: 60 });
        assert_eq!(parsed.notes.len(), 1);
        assert!((parsed.notes[0].length - 0.5).abs() < 1e-9);
    }

    #[test]
    fn write_then_parse_round_trips_notes() {
        let path = std::env::temp_dir().join(format!(
            "mihray-midi-{}-{}.mid",
            std::process::id(),
            std::thread::current().name().unwrap_or("test")
        ));
        let notes = vec![note(0, 60, 0.0, 1.0), note(0, 64, 1.5, 0.5)];
        write_notes(&path, &notes, 120.0, 480).unwrap();
        let parsed = parse_file(&path).unwrap();
        fs::remove_file(&path).ok();
        assert_eq!(parsed.notes.len(), 2);
        assert_eq!(parsed.notes[0].key, 60);
        assert!((parsed.notes[0].start - 0.0).abs() < 1e-6);
        assert!((parsed.notes[0].length - 1.0).abs() < 1e-6);
        assert!((parsed.notes[1].start - 1.5).abs() < 1e-6);
        assert!((parsed.notes[1].length - 0.5).abs() < 1e-6);
        assert_eq!(parsed.bpm, 120.0);
        assert_eq!(parsed.ppq, 480);
    }

    #[test]
    fn multi_channel_round_trip() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "mihray-midi-multichannel-{}-{}.mid",
            std::process::id(),
            nanos
        ));
        let notes = vec![
            note(0, 60, 0.0, 1.0),
            note(9, 36, 0.0, 1.0),
            note(3, 67, 2.0, 0.5),
        ];
        write_notes(&path, &notes, 120.0, 480).unwrap();
        let parsed = parse_file(&path).unwrap();
        fs::remove_file(&path).ok();
        assert_eq!(parsed.notes.len(), 3);
        let mut channels: Vec<(u8, u8, f64)> = parsed
            .notes
            .iter()
            .map(|n| (n.channel, n.key, n.start))
            .collect();
        channels.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)));
        assert_eq!(channels, vec![(0, 60, 0.0), (3, 67, 2.0), (9, 36, 0.0)]);
    }

    #[test]
    fn same_key_two_channels_pair_independently() {
        // ch0 on, ch9 on, ch9 off, ch0 off — mixing them would produce one long note.
        let track = [
            0x00, 0x90, 0x3C, 0x40, // ch0 note on key 60
            0x00, 0x99, 0x3C, 0x50, // ch9 note on key 60
            0x60, 0x89, 0x3C, 0x00, // ch9 note off key 60 at tick 96
            0x60, 0x80, 0x3C, 0x00, // ch0 note off key 60 at tick 192
            0x00, 0xFF, 0x2F, 0x00,
        ];
        let parsed = parse_bytes(&smf(96, &track)).unwrap();
        assert_eq!(parsed.notes.len(), 2);
        let ch0 = parsed.notes.iter().find(|n| n.channel == 0).unwrap();
        let ch9 = parsed.notes.iter().find(|n| n.channel == 9).unwrap();
        assert!((ch0.length - 2.0).abs() < 1e-9);
        assert!((ch9.length - 1.0).abs() < 1e-9);
    }

    #[test]
    fn velocity_zero_off_per_channel() {
        let track = [
            0x00, 0x90, 0x3C, 0x40, // ch0 on
            0x00, 0x99, 0x3C, 0x40, // ch9 on
            0x30, 0x99, 0x3C, 0x00, // ch9 off via velocity 0 at tick 48
            0x30, 0x90, 0x3C, 0x00, // ch0 off via velocity 0 at tick 96
            0x00, 0xFF, 0x2F, 0x00,
        ];
        let parsed = parse_bytes(&smf(96, &track)).unwrap();
        assert_eq!(parsed.notes.len(), 2);
        let ch0 = parsed.notes.iter().find(|n| n.channel == 0).unwrap();
        let ch9 = parsed.notes.iter().find(|n| n.channel == 9).unwrap();
        assert!((ch0.length - 1.0).abs() < 1e-9);
        assert!((ch9.length - 0.5).abs() < 1e-9);
    }

    #[test]
    fn canonical_order_includes_channel() {
        let notes = vec![note(1, 60, 0.0, 1.0), note(0, 60, 0.0, 1.0)];
        let events = events_from_notes(&notes, 120.0);
        assert_eq!(events[0].channel, 0);
        assert_eq!(events[1].channel, 1);
        assert!(matches!(events[0].event, NoteEvent::NoteOn { .. }));
        assert!(matches!(events[1].event, NoteEvent::NoteOn { .. }));
    }

    #[test]
    fn empty_note_set_round_trips() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = std::env::temp_dir().join(format!(
            "mihray-midi-empty-{}-{}.mid",
            std::process::id(),
            nanos
        ));
        write_notes(&path, &[], 120.0, 480).unwrap();
        let parsed = parse_file(&path).unwrap();
        fs::remove_file(&path).ok();
        assert!(parsed.notes.is_empty());
        assert!(parsed.events.is_empty());
        assert!((parsed.bpm - 120.0).abs() < 1e-9);
        assert_eq!(parsed.ppq, 480);
        assert!(parsed.duration < 0.1);
    }

    #[test]
    fn regenerated_events_put_note_offs_before_note_ons() {
        let notes = vec![note(0, 60, 0.0, 1.0), note(0, 60, 1.0, 1.0)];
        let events = events_from_notes(&notes, 120.0);
        assert_eq!(events[1].event, NoteEvent::NoteOff { key: 60 });
        assert_eq!(events[2].event, NoteEvent::NoteOn { key: 60, velocity: 100 });
    }

    #[test]
    fn write_notes_creates_missing_parent_dirs() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "mihray-midi-parent-{}-{}",
            std::process::id(),
            nanos
        ));
        let path = dir.join("midi/sub/x.mid");
        let notes = vec![note(0, 60, 0.0, 1.0)];
        write_notes(&path, &notes, 120.0, 480).unwrap();
        let parsed = parse_file(&path).unwrap();
        fs::remove_dir_all(&dir).ok();
        assert_eq!(parsed.notes.len(), 1);
        assert_eq!(parsed.notes[0].key, 60);
    }
}
