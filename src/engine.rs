use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use mihray::midi::NoteEvent;

pub use mihray::arrangement::ScheduledEvent;
use mihray::synth::{pan_cc, volume_cc, Synth};
use std::path::Path;
use std::sync::Arc;
mod control;
use control::Bridge;

/// 单个 MIDI 通道的乐器与混音状态。`channel` 是 0..=15 的 MIDI 通道号。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChannelState {
    pub program: u8,
    pub volume: f32,
    pub pan: f32,
    pub muted: bool,
    pub solo: bool,
    pub channel: u8,
}

/// 通道可听性：未静音，且在没有独奏时（或自己独奏时）发声。
fn channel_audible_state(channel: &ChannelState, any_solo: bool) -> bool {
    !channel.muted && (!any_solo || channel.solo)
}

/// 一次通道状态变更需要下发的 MIDI 动作（按 MIDI 通道索引）。
#[derive(Debug, Clone, PartialEq, Default)]
struct ChannelActions {
    program: [Option<u8>; 16],
    volume: [Option<u8>; 16],
    pan: [Option<u8>; 16],
    /// 需要 `all_sounds_off` 的通道（被移除或刚变为不可听）。
    silence: [bool; 16],
}

/// 纯函数：比较前后两份通道表，算出每通道要发送的 program/CC7/CC10 与静音。
fn plan_channel_actions(
    previous: &[Option<ChannelState>; 16],
    next: &[Option<ChannelState>; 16],
) -> ChannelActions {
    let any_solo_before = previous.iter().flatten().any(|channel| channel.solo);
    let any_solo_now = next.iter().flatten().any(|channel| channel.solo);
    let mut actions = ChannelActions::default();
    for slot in 0..16 {
        match (previous[slot], next[slot]) {
            (None, None) => {}
            (Some(_), None) => actions.silence[slot] = true,
            (prev, Some(channel)) => {
                if prev.is_none_or(|prev| prev.program != channel.program) {
                    actions.program[slot] = Some(channel.program);
                }
                let volume = volume_cc(channel.volume);
                if prev.map(|prev| volume_cc(prev.volume)) != Some(volume) {
                    actions.volume[slot] = Some(volume);
                }
                let pan = pan_cc(channel.pan);
                if prev.map(|prev| pan_cc(prev.pan)) != Some(pan) {
                    actions.pan[slot] = Some(pan);
                }
                let prev_audible =
                    prev.is_some_and(|prev| channel_audible_state(&prev, any_solo_before));
                let now_audible = channel_audible_state(&channel, any_solo_now);
                if prev_audible && !now_audible {
                    actions.silence[slot] = true;
                }
            }
        }
    }
    actions
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PreviewVoice {
    channel: u8,
    key: u8,
    deadline: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PreviewCommand {
    On {
        channel: u8,
        key: u8,
        velocity: u8,
        deadline: u64,
    },
    Off {
        channel: u8,
        key: u8,
    },
    CancelAll,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PreviewAction {
    NoteOn { channel: u8, key: u8, velocity: u8 },
    NoteOff { channel: u8, key: u8 },
}

#[derive(Debug)]
struct PreviewQueue {
    voices: Vec<PreviewVoice>,
    commands: Vec<PreviewCommand>,
}

impl Default for PreviewQueue {
    fn default() -> Self {
        // 同一通道、音高只保留一个试听声部。回调中不扩容。
        Self {
            voices: Vec::with_capacity(16 * 128),
            commands: Vec::with_capacity(1),
        }
    }
}

impl PreviewQueue {
    #[cfg(test)]
    fn on(&mut self, channel: u8, key: u8, velocity: u8, deadline: u64) {
        self.commands.push(PreviewCommand::On {
            channel,
            key,
            velocity,
            deadline,
        });
    }

    #[cfg(test)]
    fn off(&mut self, channel: u8, key: u8) {
        self.commands.push(PreviewCommand::Off { channel, key });
    }

    #[cfg(test)]
    fn cancel_all(&mut self) {
        self.commands.push(PreviewCommand::CancelAll);
    }

    /// 清空所有预览（pause/stop/seek/set_schedule 调用；音频随后由 all_sounds_off 静音）。
    fn clear(&mut self) {
        self.voices.clear();
        self.commands.clear();
    }

    #[cfg(test)]
    fn advance(&mut self, now: u64) -> Vec<PreviewAction> {
        let mut actions = Vec::new();
        self.dispatch_pending(now, |action| actions.push(action));
        actions
    }

    /// 音频回调推进：先处理到期音符，再排空命令，最后再检查一次零长度预览。
    fn dispatch_pending(&mut self, now: u64, mut emit: impl FnMut(PreviewAction)) {
        self.expire(now, &mut emit);
        for command in self.commands.drain(..) {
            match command {
                PreviewCommand::On {
                    channel,
                    key,
                    velocity,
                    deadline,
                } => {
                    if let Some(index) = self
                        .voices
                        .iter()
                        .position(|voice| voice.channel == channel && voice.key == key)
                    {
                        self.voices.remove(index);
                        emit(PreviewAction::NoteOff { channel, key });
                    }
                    emit(PreviewAction::NoteOn {
                        channel,
                        key,
                        velocity,
                    });
                    self.voices.push(PreviewVoice {
                        channel,
                        key,
                        deadline,
                    });
                }
                PreviewCommand::Off { channel, key } => {
                    if let Some(index) = self
                        .voices
                        .iter()
                        .position(|voice| voice.channel == channel && voice.key == key)
                    {
                        self.voices.remove(index);
                        emit(PreviewAction::NoteOff { channel, key });
                    }
                }
                PreviewCommand::CancelAll => {
                    for voice in self.voices.drain(..) {
                        emit(PreviewAction::NoteOff {
                            channel: voice.channel,
                            key: voice.key,
                        });
                    }
                }
            }
        }
        self.expire(now, &mut emit);
    }

    fn expire(&mut self, now: u64, emit: &mut impl FnMut(PreviewAction)) {
        let mut index = 0;
        while index < self.voices.len() {
            if self.voices[index].deadline <= now {
                let voice = self.voices.remove(index);
                emit(PreviewAction::NoteOff {
                    channel: voice.channel,
                    key: voice.key,
                });
            } else {
                index += 1;
            }
        }
    }
}

#[derive(Default)]
struct State {
    events: Vec<ScheduledEvent>,
    next_event: usize,
    position: f64,
    duration: f64,
    playing: bool,
    loop_playback: bool,
    channels: [Option<ChannelState>; 16],
    previews: PreviewQueue,
    rendered_samples: u64,
}

impl State {
    fn render(&mut self, synth: &Synth, rate: f64, left: &mut [f32], right: &mut [f32]) {
        let mut offset = 0;
        while self.playing && offset < left.len() {
            let remaining = ((self.duration - self.position) * rate).round().max(1.) as usize;
            let frames = remaining.min(left.len() - offset);
            let end = if frames == remaining {
                self.duration
            } else {
                self.position + frames as f64 / rate
            };
            let range = offset..offset + frames;
            self.next_event += synth.render_scheduled(
                &self.events[self.next_event..],
                self.position..end,
                rate,
                &mut left[range.clone()],
                &mut right[range],
            );
            offset += frames;
            self.position = end;
            if frames == remaining {
                synth.all_sounds_off(None);
                if self.loop_playback {
                    self.position = 0.;
                    self.next_event = 0;
                } else {
                    self.playing = false;
                }
            }
        }
        synth.render(&mut left[offset..], &mut right[offset..]);
        self.rendered_samples = self.rendered_samples.saturating_add(left.len() as u64);
    }
}

fn events_after(events: &[ScheduledEvent], position: f64) -> usize {
    events.partition_point(|event| event.time < position)
}

pub struct Engine {
    // 先于 synth 销毁，避免回调使用已释放的指针。
    _stream: cpal::Stream,
    bridge: Arc<Bridge>,
    duration: std::cell::Cell<f64>,
    sample_rate: f64,
}

impl Engine {
    pub fn new(soundfont: &Path, sample_rate_override: Option<u32>) -> Result<Self, String> {
        let host = cpal::default_host();
        let device = host
            .default_output_device()
            .ok_or_else(|| "找不到默认音频输出设备".to_owned())?;

        let default_config = device
            .default_output_config()
            .map_err(|e| format!("读取音频配置失败: {e}"))?;
        let config = if default_config.sample_format() == cpal::SampleFormat::F32 {
            default_config
        } else {
            device
                .supported_output_configs()
                .map_err(|e| format!("枚举音频配置失败: {e}"))?
                .find(|config| config.sample_format() == cpal::SampleFormat::F32)
                .ok_or_else(|| "音频设备不支持 f32 输出".to_owned())?
                .with_max_sample_rate()
        };
        let mut stream_config = config.config();
        if let Some(rate) = sample_rate_override {
            stream_config.sample_rate = rate;
        }
        let sample_rate = stream_config.sample_rate as f64;

        let mut synth = Synth::new(sample_rate)?;
        synth.load_soundfont(soundfont)?;

        let mut state = State::default();
        let bridge = Arc::new(Bridge::default());
        let callback = bridge.clone();
        let channels = stream_config.channels as usize;
        let mut left = vec![0.0f32; 4096];
        let mut right = vec![0.0f32; 4096];

        let stream = device
            .build_output_stream(
                stream_config,
                move |data: &mut [f32], _| {
                    for data in data.chunks_mut(left.len() * channels) {
                        let frames = data.len() / channels;
                        callback.begin(&mut state, &mut synth);
                        state.render(
                            &synth,
                            sample_rate,
                            &mut left[..frames],
                            &mut right[..frames],
                        );
                        callback.report(&state);
                        for frame in 0..frames {
                            let base = frame * channels;
                            data[base] = left[frame];
                            if channels > 1 {
                                data[base + 1] = right[frame];
                                for channel in 2..channels {
                                    data[base + channel] = 0.0;
                                }
                            }
                        }
                    }
                },
                |err| eprintln!("音频输出错误: {err}"),
                None,
            )
            .map_err(|e| format!("启动音频流失败: {e}"))?;
        stream.play().map_err(|e| format!("播放音频流失败: {e}"))?;

        Ok(Self {
            _stream: stream,
            bridge,
            duration: std::cell::Cell::new(0.),
            sample_rate,
        })
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn channel(channel: u8, muted: bool, solo: bool) -> ChannelState {
        ChannelState {
            program: 0,
            volume: 0.8,
            pan: 0.0,
            muted,
            solo,
            channel,
        }
    }

    #[test]
    fn channel_audibility_matrix_respects_solo() {
        let plain = channel(0, false, false);
        let muted = channel(0, true, false);
        let solo = channel(0, false, true);
        let muted_solo = channel(0, true, true);
        assert!(channel_audible_state(&plain, false));
        assert!(!channel_audible_state(&muted, false));
        assert!(channel_audible_state(&solo, false));
        assert!(!channel_audible_state(&muted_solo, false));
        assert!(!channel_audible_state(&plain, true));
        assert!(!channel_audible_state(&muted, true));
        assert!(channel_audible_state(&solo, true));
        assert!(!channel_audible_state(&muted_solo, true));
    }

    #[test]
    fn plan_dispatches_per_midi_channel_slot() {
        let mut next = [None; 16];
        next[3] = Some(ChannelState {
            program: 40,
            volume: 1.0,
            pan: -1.0,
            muted: false,
            solo: false,
            channel: 3,
        });
        let actions = plan_channel_actions(&[None; 16], &next);
        for slot in 0..16 {
            if slot == 3 {
                assert_eq!(actions.program[slot], Some(40));
                assert_eq!(actions.volume[slot], Some(127));
                assert_eq!(actions.pan[slot], Some(0));
            } else {
                assert_eq!(actions.program[slot], None);
                assert_eq!(actions.volume[slot], None);
                assert_eq!(actions.pan[slot], None);
            }
        }
    }

    #[test]
    fn plan_silences_removed_and_newly_inaudible_channels() {
        let mut previous = [None; 16];
        previous[2] = Some(channel(2, false, false));
        previous[5] = Some(channel(5, false, false));
        let mut next = [None; 16];
        next[5] = Some(channel(5, true, false));
        let actions = plan_channel_actions(&previous, &next);
        assert!(actions.silence[2], "removed channel must be silenced");
        assert!(
            actions.silence[5],
            "newly inaudible channel must be silenced"
        );
        assert!(!actions.silence[0]);
    }

    #[test]
    fn preview_dispatch_reuses_storage_for_every_channel_and_key() {
        let mut previews = PreviewQueue::default();
        let voices = previews.voices.capacity();
        for channel in 0..16 {
            for key in 0..128 {
                previews.on(channel, key, 90, 10);
            }
        }
        let commands = previews.commands.capacity();
        previews.dispatch_pending(0, |_| {});
        assert_eq!(previews.voices.len(), 2048);
        assert_eq!(previews.voices.capacity(), voices);
        assert_eq!(previews.commands.capacity(), commands);
        previews.dispatch_pending(10, |_| {});
        assert!(previews.voices.is_empty());
    }

    #[test]
    fn preview_deadline_sends_note_off_without_transport() {
        let mut previews = PreviewQueue::default();
        previews.on(2, 60, 100, 100);
        assert_eq!(
            previews.advance(0),
            vec![PreviewAction::NoteOn {
                channel: 2,
                key: 60,
                velocity: 100
            }]
        );
        assert!(previews.advance(99).is_empty());
        assert_eq!(
            previews.advance(100),
            vec![PreviewAction::NoteOff {
                channel: 2,
                key: 60
            }]
        );
    }

    #[test]
    fn preview_retrigger_sends_off_before_on() {
        let mut previews = PreviewQueue::default();
        previews.on(2, 60, 100, 100);
        assert_eq!(previews.advance(0).len(), 1);
        previews.on(2, 60, 110, 200);
        assert_eq!(
            previews.advance(50),
            vec![
                PreviewAction::NoteOff {
                    channel: 2,
                    key: 60
                },
                PreviewAction::NoteOn {
                    channel: 2,
                    key: 60,
                    velocity: 110
                },
            ]
        );
    }

    #[test]
    fn preview_cancel_all_flushes_active_voices() {
        let mut previews = PreviewQueue::default();
        previews.on(2, 60, 100, 1000);
        previews.on(3, 62, 100, 1000);
        assert_eq!(previews.advance(0).len(), 2);
        previews.cancel_all();
        assert_eq!(
            previews.advance(1),
            vec![
                PreviewAction::NoteOff {
                    channel: 2,
                    key: 60
                },
                PreviewAction::NoteOff {
                    channel: 3,
                    key: 62
                },
            ]
        );
        assert!(previews.advance(2).is_empty());
    }

    #[test]
    fn preview_clear_drops_pending_commands() {
        let mut previews = PreviewQueue::default();
        previews.on(2, 60, 100, 10);
        previews.clear();
        assert!(previews.advance(0).is_empty());
    }

    #[test]
    fn preview_hold_survives_large_advance_and_preview_off_emits_note_off() {
        let mut previews = PreviewQueue::default();
        previews.on(2, 60, 100, u64::MAX);
        assert_eq!(
            previews.advance(0),
            vec![PreviewAction::NoteOn {
                channel: 2,
                key: 60,
                velocity: 100
            }]
        );
        assert!(previews.advance(u64::MAX - 1).is_empty());

        previews.off(2, 60);
        assert_eq!(
            previews.advance(u64::MAX - 1),
            vec![PreviewAction::NoteOff {
                channel: 2,
                key: 60
            }]
        );
    }

    #[test]
    fn zero_length_preview_turns_off_in_same_block() {
        let mut previews = PreviewQueue::default();
        previews.on(2, 60, 100, 0);
        assert_eq!(
            previews.advance(0),
            vec![
                PreviewAction::NoteOn {
                    channel: 2,
                    key: 60,
                    velocity: 100
                },
                PreviewAction::NoteOff {
                    channel: 2,
                    key: 60
                },
            ]
        );
    }

    #[test]
    fn seek_uses_first_event_after_position() {
        let events = vec![
            ScheduledEvent {
                time: 1.0,
                channel: 0,
                event: NoteEvent::NoteOn {
                    key: 60,
                    velocity: 100,
                },
            },
            ScheduledEvent {
                time: 2.0,
                channel: 0,
                event: NoteEvent::NoteOff { key: 60 },
            },
            ScheduledEvent {
                time: 3.0,
                channel: 0,
                event: NoteEvent::NoteOn {
                    key: 62,
                    velocity: 100,
                },
            },
        ];
        // 事件恰好落在 position 上时不应被跳过（time >= position）。
        assert_eq!(events_after(&events, 0.0), 0);
        assert_eq!(events_after(&events, 1.0), 0);
        assert_eq!(events_after(&events, 2.5), 2);
        // 没有更晚的事件时返回长度。
        assert_eq!(events_after(&events, 9.0), 3);
        // 略晚于 1.0 时跳过 1.0 的事件。
        assert_eq!(events_after(&events, 1.0 + 1e-9), 1);
    }

    #[test]
    fn seek_at_zero_keeps_first_note_on() {
        let events = vec![
            ScheduledEvent {
                time: 0.0,
                channel: 0,
                event: NoteEvent::NoteOn {
                    key: 60,
                    velocity: 100,
                },
            },
            ScheduledEvent {
                time: 1.0,
                channel: 0,
                event: NoteEvent::NoteOff { key: 60 },
            },
        ];
        // Stop() -> seek(0.0) -> Play() 不能丢掉 t=0 的音符。
        assert_eq!(events_after(&events, 0.0), 0);
    }

    #[test]
    fn seek_between_events_skips_earlier() {
        let events = vec![
            ScheduledEvent {
                time: 1.0,
                channel: 0,
                event: NoteEvent::NoteOn {
                    key: 60,
                    velocity: 100,
                },
            },
            ScheduledEvent {
                time: 2.0,
                channel: 0,
                event: NoteEvent::NoteOff { key: 60 },
            },
        ];
        assert_eq!(events_after(&events, 0.5), 0);
        assert_eq!(events_after(&events, 1.0 + 1e-9), 1);
    }

    #[test]
    #[ignore = "requires audio device and soundfont"]
    fn engine_opens_output_device() {
        let engine = Engine::new(Path::new("/usr/share/soundfonts/FluidR3_GM.sf2"), None)
            .expect("open output device");
        assert!(engine.sample_rate() > 0);
        engine.set_schedule(Vec::new(), 10., Vec::new());
        engine.play();
        let wait_for = |condition: &dyn Fn() -> bool| {
            let start = std::time::Instant::now();
            while !condition() {
                assert!(start.elapsed().as_secs() < 3, "音频回调未响应传输命令");
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        };
        wait_for(&|| engine.position() > 0. && engine.is_playing());
        engine.seek(5.);
        wait_for(&|| engine.position() >= 5.);
        engine.stop();
        wait_for(&|| engine.position() == 0. && !engine.is_playing());
    }

    #[test]
    #[ignore = "requires soundfont"]
    fn synth_renders_audio() {
        let synth = Synth::new(48_000.0).unwrap();
        synth
            .load_soundfont(Path::new("/usr/share/soundfonts/FluidR3_GM.sf2"))
            .unwrap();
        synth.program(0, 0);
        let events = [
            ScheduledEvent {
                time: 0.025,
                channel: 0,
                event: NoteEvent::NoteOn {
                    key: 60,
                    velocity: 100,
                },
            },
            ScheduledEvent {
                time: 0.1,
                channel: 0,
                event: NoteEvent::NoteOff { key: 60 },
            },
        ];
        let mut left = vec![0.0f32; 4800];
        let mut right = vec![0.0f32; 4800];
        let consumed = synth.render_scheduled(&events, 0.0..0.1, 48000., &mut left, &mut right);
        assert_eq!(consumed, 1);
        assert!(left[..1200].iter().all(|x| x.abs() < 1e-6));
        let rms = (left.iter().map(|s| s * s).sum::<f32>() / left.len() as f32).sqrt();
        println!("RMS: {rms}");
        assert!(rms > 1e-4, "RMS 过低: {rms}");
    }
}
