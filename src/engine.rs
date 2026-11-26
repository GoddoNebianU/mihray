use mihray::midi::NoteEvent;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

pub use mihray::arrangement::ScheduledEvent;
use std::ffi::{c_int, c_void, CString};
use std::path::Path;
use std::sync::{Arc, Mutex};

mod ffi {
    use std::ffi::{c_char, c_double, c_int, c_void};

    #[link(name = "fluidsynth")]
    unsafe extern "C" {
        pub fn new_fluid_settings() -> *mut c_void;
        pub fn delete_fluid_settings(settings: *mut c_void);
        pub fn fluid_settings_setnum(settings: *mut c_void, name: *const c_char, value: c_double)
            -> c_int;
        pub fn new_fluid_synth(settings: *mut c_void) -> *mut c_void;
        pub fn delete_fluid_synth(synth: *mut c_void);
        pub fn fluid_synth_sfload(synth: *mut c_void, path: *const c_char, reset_presets: c_int)
            -> c_int;
        pub fn fluid_synth_program_change(synth: *mut c_void, chan: c_int, program: c_int) -> c_int;
        pub fn fluid_synth_noteon(synth: *mut c_void, chan: c_int, key: c_int, vel: c_int) -> c_int;
        pub fn fluid_synth_noteoff(synth: *mut c_void, chan: c_int, key: c_int) -> c_int;
        pub fn fluid_synth_cc(synth: *mut c_void, chan: c_int, ctrl: c_int, value: c_int) -> c_int;
        pub fn fluid_synth_all_sounds_off(synth: *mut c_void, chan: c_int) -> c_int;
        pub fn fluid_synth_write_float(
            synth: *mut c_void,
            len: c_int,
            left: *mut c_void,
            left_offset: c_int,
            left_stride: c_int,
            right: *mut c_void,
            right_offset: c_int,
            right_stride: c_int,
        ) -> c_int;
    }
}

pub struct Synth {
    /// FluidSynth 不复制 settings，synth 使用期间必须保持其存活。
    settings: *mut c_void,
    ptr: *mut c_void,
}

// FluidSynth 的 API 本身是线程安全的；音频回调与 UI 共享同一个 synth。
unsafe impl Send for Synth {}
unsafe impl Sync for Synth {}

impl Synth {
    fn new(sample_rate: f64) -> Result<Self, String> {
        unsafe {
            let settings = ffi::new_fluid_settings();
            if settings.is_null() {
                return Err("无法创建 FluidSynth settings".to_owned());
            }
            ffi::fluid_settings_setnum(settings, c"synth.sample-rate".as_ptr(), sample_rate);
            let ptr = ffi::new_fluid_synth(settings);
            if ptr.is_null() {
                ffi::delete_fluid_settings(settings);
                Err("无法创建 FluidSynth synth".to_owned())
            } else {
                Ok(Self { settings, ptr })
            }
        }
    }

    fn load_soundfont(&self, path: &Path) -> Result<(), String> {
        let path = CString::new(path.to_string_lossy().as_bytes())
            .map_err(|_| format!("SoundFont 路径含 NUL: {}", path.display()))?;
        let id = unsafe { ffi::fluid_synth_sfload(self.ptr, path.as_ptr(), 1) };
        if id < 0 {
            Err(format!("加载 SoundFont {} 失败", path.to_string_lossy()))
        } else {
            Ok(())
        }
    }

    fn program(&self, channel: usize, program: u8) {
        unsafe {
            ffi::fluid_synth_program_change(self.ptr, channel as c_int, program as c_int);
        }
    }

    fn cc(&self, channel: usize, controller: u8, value: u8) {
        unsafe {
            ffi::fluid_synth_cc(self.ptr, channel as c_int, controller as c_int, value as c_int);
        }
    }

    fn dispatch(&self, channel: usize, event: &NoteEvent) {
        match *event {
            NoteEvent::NoteOn { key, velocity } => unsafe {
                ffi::fluid_synth_noteon(self.ptr, channel as c_int, key as c_int, velocity as c_int);
            },
            NoteEvent::NoteOff { key } => unsafe {
                ffi::fluid_synth_noteoff(self.ptr, channel as c_int, key as c_int);
            },
            NoteEvent::ControlChange { controller, value } => self.cc(channel, controller, value),
        }
    }

    fn all_sounds_off(&self, channel: Option<usize>) {
        let channels = match channel {
            Some(ch) => ch..ch + 1,
            None => 0..16,
        };
        for ch in channels {
            unsafe {
                ffi::fluid_synth_all_sounds_off(self.ptr, ch as c_int);
            }
        }
    }

    fn render(&self, frames: usize, left: &mut [f32], right: &mut [f32]) {
        unsafe {
            ffi::fluid_synth_write_float(
                self.ptr,
                frames as c_int,
                left.as_mut_ptr() as *mut c_void,
                0,
                1,
                right.as_mut_ptr() as *mut c_void,
                0,
                1,
            );
        }
    }
}

impl Drop for Synth {
    fn drop(&mut self) {
        unsafe {
            ffi::delete_fluid_synth(self.ptr);
            ffi::delete_fluid_settings(self.settings);
        }
    }
}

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

fn volume_cc(volume: f32) -> u8 {
    (volume.clamp(0.0, 1.0) * 127.0).round() as u8
}

fn pan_cc(pan: f32) -> u8 {
    (((pan.clamp(-1.0, 1.0) + 1.0) * 0.5) * 127.0).round() as u8
}

/// 通道可听性：未静音，且在没有独奏时（或自己独奏时）发声。
fn channel_audible_state(channel: &ChannelState, any_solo: bool) -> bool {
    !channel.muted && (!any_solo || channel.solo)
}

/// 一次通道状态变更需要下发的 MIDI 动作（按 MIDI 通道索引）。
#[derive(Debug, Clone, PartialEq)]
struct ChannelActions {
    program: [Option<u8>; 16],
    volume: [Option<u8>; 16],
    pan: [Option<u8>; 16],
    /// 需要 `all_sounds_off` 的通道（被移除或刚变为不可听）。
    silence: [bool; 16],
}

impl Default for ChannelActions {
    fn default() -> Self {
        Self {
            program: [None; 16],
            volume: [None; 16],
            pan: [None; 16],
            silence: [false; 16],
        }
    }
}

/// 纯函数：比较前后两份通道表，算出每通道要发送的 program/CC7/CC10 与静音。
fn plan_channel_actions(
    previous: &[Option<ChannelState>; 16],
    next: &[Option<ChannelState>; 16],
) -> ChannelActions {
    let any_solo_before = previous
        .iter()
        .flatten()
        .any(|channel| channel.solo);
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
    NoteOn {
        channel: u8,
        key: u8,
        velocity: u8,
    },
    NoteOff {
        channel: u8,
        key: u8,
    },
}

#[derive(Debug, Default)]
struct PreviewQueue {
    voices: Vec<PreviewVoice>,
    commands: Vec<PreviewCommand>,
}

impl PreviewQueue {
    fn on(&mut self, channel: u8, key: u8, velocity: u8, deadline: u64) {
        self.commands.push(PreviewCommand::On {
            channel,
            key,
            velocity,
            deadline,
        });
    }

    fn off(&mut self, channel: u8, key: u8) {
        self.commands.push(PreviewCommand::Off { channel, key });
    }

    fn cancel_all(&mut self) {
        self.commands.push(PreviewCommand::CancelAll);
    }

    /// 清空所有预览（pause/stop/seek/set_schedule 调用；音频随后由 all_sounds_off 静音）。
    fn clear(&mut self) {
        self.voices.clear();
        self.commands.clear();
    }

    /// 音频回调推进：先处理到期音符，再排空命令，最后再检查一次零长度预览。
    fn advance(&mut self, now: u64) -> Vec<PreviewAction> {
        let mut actions = Vec::new();
        self.expire(now, &mut actions);
        for command in std::mem::take(&mut self.commands) {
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
                        actions.push(PreviewAction::NoteOff { channel, key });
                    }
                    actions.push(PreviewAction::NoteOn {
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
                        actions.push(PreviewAction::NoteOff { channel, key });
                    }
                }
                PreviewCommand::CancelAll => {
                    for voice in self.voices.drain(..) {
                        actions.push(PreviewAction::NoteOff {
                            channel: voice.channel,
                            key: voice.key,
                        });
                    }
                }
            }
        }
        self.expire(now, &mut actions);
        actions
    }

    fn expire(&mut self, now: u64, actions: &mut Vec<PreviewAction>) {
        let mut index = 0;
        while index < self.voices.len() {
            if self.voices[index].deadline <= now {
                let voice = self.voices.remove(index);
                actions.push(PreviewAction::NoteOff {
                    channel: voice.channel,
                    key: voice.key,
                });
            } else {
                index += 1;
            }
        }
    }
}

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

fn events_after(events: &[ScheduledEvent], position: f64) -> usize {
    events.partition_point(|event| event.time < position)
}

pub struct Engine {
    // 先于 synth 销毁，避免回调使用已释放的指针。
    _stream: cpal::Stream,
    synth: Arc<Synth>,
    state: Arc<Mutex<State>>,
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

        let synth = Arc::new(Synth::new(sample_rate)?);
        synth.load_soundfont(soundfont)?;

        let state = Arc::new(Mutex::new(State {
            events: Vec::new(),
            next_event: 0,
            position: 0.0,
            duration: 0.0,
            playing: false,
            loop_playback: false,
            channels: [None; 16],
            previews: PreviewQueue::default(),
            rendered_samples: 0,
        }));

        let callback_state = Arc::clone(&state);
        let callback_synth = Arc::clone(&synth);
        let channels = stream_config.channels as usize;
        let mut left = vec![0.0f32; 4096];
        let mut right = vec![0.0f32; 4096];

        let stream = device
            .build_output_stream(
                stream_config,
                move |data: &mut [f32], _| {
                    let frames = data.len() / channels;
                    if frames > left.len() {
                        left.resize(frames, 0.0);
                        right.resize(frames, 0.0);
                    }
                    {
                        let mut state = callback_state.lock().unwrap();
                        let rendered_samples = state.rendered_samples;
                        let preview_actions = state.previews.advance(rendered_samples);
                        for action in preview_actions {
                            match action {
                                PreviewAction::NoteOn {
                                    channel,
                                    key,
                                    velocity,
                                } => callback_synth.dispatch(
                                    usize::from(channel),
                                    &NoteEvent::NoteOn { key, velocity },
                                ),
                                PreviewAction::NoteOff { channel, key } => callback_synth
                                    .dispatch(usize::from(channel), &NoteEvent::NoteOff { key }),
                            }
                        }
                        if state.playing && state.duration > 0.0 {
                            let end = state.position + frames as f64 / sample_rate;
                            while state.next_event < state.events.len()
                                && state.events[state.next_event].time < end
                            {
                                let scheduled = &state.events[state.next_event];
                                callback_synth.dispatch(
                                    usize::from(scheduled.channel.min(15)),
                                    &scheduled.event,
                                );
                                state.next_event += 1;
                            }
                            state.position = end;
                            if state.position >= state.duration {
                                if state.loop_playback {
                                    state.position = 0.0;
                                    state.next_event = 0;
                                } else {
                                    state.position = state.duration;
                                    state.playing = false;
                                }
                                callback_synth.all_sounds_off(None);
                            }
                        }
                        state.rendered_samples =
                            state.rendered_samples.saturating_add(frames as u64);
                    }
                    callback_synth.render(frames, &mut left[..frames], &mut right[..frames]);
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
                },
                |err| eprintln!("音频输出错误: {err}"),
                None,
            )
            .map_err(|e| format!("启动音频流失败: {e}"))?;
        stream.play().map_err(|e| format!("播放音频流失败: {e}"))?;

        Ok(Self {
            _stream: stream,
            synth,
            state,
            sample_rate,
        })
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate as u32
    }

    pub fn set_schedule(
        &self,
        events: Vec<ScheduledEvent>,
        duration: f64,
        channels: Vec<ChannelState>,
    ) {
        {
            let mut state = self.state.lock().unwrap();
            state.events = events;
            state.duration = duration;
            state.next_event = events_after(&state.events, state.position);
            state.previews.clear();
        }
        self.apply_channels(&channels);
        self.synth.all_sounds_off(None);
    }

    pub fn reload_soundfont(
        &self,
        path: &Path,
        channels: &[ChannelState],
    ) -> Result<(), String> {
        self.synth.load_soundfont(path)?;
        self.state.lock().unwrap().channels = [None; 16];
        self.apply_channels(channels);
        self.synth.all_sounds_off(None);
        Ok(())
    }

    pub fn apply_channels(&self, channels: &[ChannelState]) {
        // 持锁期间只读写缓存状态，FFI 调用必须在释放锁之后进行。
        let (previous, next) = {
            let mut state = self.state.lock().unwrap();
            let previous = state.channels;
            let mut next = [None; 16];
            for channel in channels {
                next[usize::from(channel.channel.min(15))] = Some(*channel);
            }
            state.channels = next;
            (previous, next)
        };
        let actions = plan_channel_actions(&previous, &next);
        for slot in 0..16 {
            if let Some(program) = actions.program[slot] {
                self.synth.program(slot, program);
            }
            if let Some(volume) = actions.volume[slot] {
                self.synth.cc(slot, 7, volume);
            }
            if let Some(pan) = actions.pan[slot] {
                self.synth.cc(slot, 10, pan);
            }
            if actions.silence[slot] {
                self.synth.all_sounds_off(Some(slot));
            }
        }
    }

    /// 排队一个预览音符；真正的 FluidSynth 调用只发生在音频回调里。
    pub fn preview_on(&self, channel: u8, key: u8, velocity: u8, duration: f64) {
        let mut state = self.state.lock().unwrap();
        let frames = if duration.is_finite() && duration > 0.0 {
            (duration * self.sample_rate).ceil().min(u64::MAX as f64) as u64
        } else {
            0
        };
        let deadline = state.rendered_samples.saturating_add(frames);
        state.previews.on(
            channel.min(15),
            key.min(127),
            velocity.clamp(1, 127),
            deadline,
        );
    }

    pub fn preview_off(&self, channel: u8, key: u8) {
        let mut state = self.state.lock().unwrap();
        state.previews.off(channel.min(15), key.min(127));
    }

    /// 持续试听：使用无限截止时间，直到显式 `preview_off`/`cancel_all`。
    pub fn preview_hold(&self, channel: u8, key: u8, velocity: u8) {
        let mut state = self.state.lock().unwrap();
        state.previews.on(
            channel.min(15),
            key.min(127),
            velocity.clamp(1, 127),
            u64::MAX,
        );
    }

    pub fn preview_cancel_all(&self) {
        let mut state = self.state.lock().unwrap();
        state.previews.cancel_all();
    }

    pub fn play(&self) {
        let mut state = self.state.lock().unwrap();
        if state.duration > 0.0 && state.position >= state.duration {
            state.position = 0.0;
            state.next_event = 0;
        }
        state.playing = true;
    }

    pub fn pause(&self) {
        {
            let mut state = self.state.lock().unwrap();
            state.playing = false;
            state.previews.clear();
        }
        self.synth.all_sounds_off(None);
    }

    pub fn stop(&self) {
        {
            let mut state = self.state.lock().unwrap();
            state.playing = false;
            state.position = 0.0;
            state.next_event = 0;
            state.previews.clear();
        }
        self.synth.all_sounds_off(None);
    }

    pub fn toggle(&self) {
        if self.is_playing() {
            self.pause();
        } else {
            self.play();
        }
    }

    pub fn seek(&self, position: f64) {
        let mut state = self.state.lock().unwrap();
        state.position = position.clamp(0.0, state.duration);
        state.next_event = events_after(&state.events, state.position);
        state.previews.clear();
        drop(state);
        self.synth.all_sounds_off(None);
    }

    pub fn set_loop(&self, enabled: bool) {
        self.state.lock().unwrap().loop_playback = enabled;
    }

    pub fn is_playing(&self) -> bool {
        self.state.lock().unwrap().playing
    }

    pub fn position(&self) -> f64 {
        self.state.lock().unwrap().position
    }

    pub fn duration(&self) -> f64 {
        self.state.lock().unwrap().duration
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
        assert!(actions.silence[5], "newly inaudible channel must be silenced");
        assert!(!actions.silence[0]);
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
            ScheduledEvent { time: 1.0, channel: 0, event: NoteEvent::NoteOn { key: 60, velocity: 100 } },
            ScheduledEvent { time: 2.0, channel: 0, event: NoteEvent::NoteOff { key: 60 } },
            ScheduledEvent { time: 3.0, channel: 0, event: NoteEvent::NoteOn { key: 62, velocity: 100 } },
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
            ScheduledEvent { time: 0.0, channel: 0, event: NoteEvent::NoteOn { key: 60, velocity: 100 } },
            ScheduledEvent { time: 1.0, channel: 0, event: NoteEvent::NoteOff { key: 60 } },
        ];
        // Stop() -> seek(0.0) -> Play() 不能丢掉 t=0 的音符。
        assert_eq!(events_after(&events, 0.0), 0);
    }

    #[test]
    fn seek_between_events_skips_earlier() {
        let events = vec![
            ScheduledEvent { time: 1.0, channel: 0, event: NoteEvent::NoteOn { key: 60, velocity: 100 } },
            ScheduledEvent { time: 2.0, channel: 0, event: NoteEvent::NoteOff { key: 60 } },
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
    }

    #[test]
    #[ignore = "requires soundfont"]
    fn synth_renders_audio() {
        let synth = Synth::new(48_000.0).unwrap();
        synth
            .load_soundfont(Path::new("/usr/share/soundfonts/FluidR3_GM.sf2"))
            .unwrap();
        synth.program(0, 0);
        synth.dispatch(0, &NoteEvent::NoteOn { key: 60, velocity: 100 });
        let mut left = vec![0.0f32; 4800];
        let mut right = vec![0.0f32; 4800];
        synth.render(4800, &mut left, &mut right);
        let rms = (left.iter().map(|s| s * s).sum::<f32>() / left.len() as f32).sqrt();
        println!("RMS: {rms}");
        assert!(rms > 1e-4, "RMS 过低: {rms}");
    }
}
