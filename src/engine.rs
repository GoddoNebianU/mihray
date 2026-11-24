use mihray::midi::{NoteEvent, ParsedMidi};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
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

#[derive(Debug, Clone, PartialEq)]
pub struct ScheduledEvent {
    pub time: f64,
    pub track: usize,
    pub event: NoteEvent,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TrackState {
    pub program: u8,
    pub volume: f32,
    pub muted: bool,
}

struct State {
    events: Vec<ScheduledEvent>,
    next_event: usize,
    position: f64,
    duration: f64,
    playing: bool,
    loop_playback: bool,
    tracks: Vec<TrackState>,
}

/// 把每个 scene 的相对时间平移到时间线绝对时间，并按时间排序。
pub fn build_schedule<'a>(
    scenes: impl IntoIterator<Item = (usize, f64, &'a ParsedMidi)>,
) -> Vec<ScheduledEvent> {
    let mut events = Vec::new();
    for (track, start, midi) in scenes {
        for timed in &midi.events {
            events.push(ScheduledEvent {
                time: start + timed.time,
                track,
                event: timed.event.clone(),
            });
        }
    }
    events.sort_by(|a, b| a.time.total_cmp(&b.time));
    events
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
            tracks: Vec::new(),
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
                        if state.playing && state.duration > 0.0 {
                            let end = state.position + frames as f64 / sample_rate;
                            while state.next_event < state.events.len()
                                && state.events[state.next_event].time < end
                            {
                                let scheduled = &state.events[state.next_event];
                                if scheduled.track < 16
                                    && state
                                        .tracks
                                        .get(scheduled.track)
                                        .is_some_and(|track| !track.muted)
                                {
                                    callback_synth.dispatch(scheduled.track, &scheduled.event);
                                }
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
        tracks: Vec<TrackState>,
    ) {
        {
            let mut state = self.state.lock().unwrap();
            state.events = events;
            state.duration = duration;
            state.next_event = events_after(&state.events, state.position);
        }
        self.apply_tracks(&tracks);
        self.synth.all_sounds_off(None);
    }

    pub fn reload_soundfont(&self, path: &Path, tracks: &[TrackState]) -> Result<(), String> {
        self.synth.load_soundfont(path)?;
        self.state.lock().unwrap().tracks.clear();
        self.apply_tracks(tracks);
        self.synth.all_sounds_off(None);
        Ok(())
    }

    pub fn apply_tracks(&self, tracks: &[TrackState]) {
        // 持锁期间只读写缓存状态，FFI 调用必须在释放锁之后进行。
        let previous = {
            let mut state = self.state.lock().unwrap();
            let previous = state.tracks.clone();
            state.tracks = tracks.to_vec();
            previous
        };
        for (channel, track) in tracks.iter().take(16).enumerate() {
            let prev = previous.get(channel);
            if prev.is_none_or(|prev| prev.program != track.program) {
                self.synth.program(channel, track.program);
            }
            let volume = (track.volume.clamp(0.0, 1.0) * 127.0).round() as u8;
            if prev.is_none_or(|prev| {
                (prev.volume.clamp(0.0, 1.0) * 127.0).round() as u8 != volume
            }) {
                self.synth.cc(channel, 7, volume);
            }
            if track.muted && !prev.is_some_and(|prev| prev.muted) {
                self.synth.all_sounds_off(Some(channel));
            }
        }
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
        self.state.lock().unwrap().playing = false;
        self.synth.all_sounds_off(None);
    }

    pub fn stop(&self) {
        {
            let mut state = self.state.lock().unwrap();
            state.playing = false;
            state.position = 0.0;
            state.next_event = 0;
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
    use mihray::midi::{TimedEvent, NoteEvent};

    #[test]
    fn schedule_offsets_scenes_and_sorts_overlaps() {
        let first = ParsedMidi {
            events: vec![TimedEvent {
                time: 2.0,
                event: NoteEvent::NoteOn { key: 60, velocity: 90 },
            }],
            duration: 2.0,
            ..Default::default()
        };
        let second = ParsedMidi {
            events: vec![TimedEvent {
                time: 0.5,
                event: NoteEvent::NoteOff { key: 62 },
            }],
            duration: 0.5,
            ..Default::default()
        };
        let events = build_schedule([(0, 10.0, &first), (1, 10.0, &second)]);
        assert_eq!(events.len(), 2);
        assert!((events[0].time - 10.5).abs() < 1e-9);
        assert_eq!(events[0].track, 1);
        assert!((events[1].time - 12.0).abs() < 1e-9);
        assert_eq!(events[1].track, 0);
    }

    #[test]
    fn seek_uses_first_event_after_position() {
        let events = vec![
            ScheduledEvent { time: 1.0, track: 0, event: NoteEvent::NoteOn { key: 60, velocity: 100 } },
            ScheduledEvent { time: 2.0, track: 0, event: NoteEvent::NoteOff { key: 60 } },
            ScheduledEvent { time: 3.0, track: 0, event: NoteEvent::NoteOn { key: 62, velocity: 100 } },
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
            ScheduledEvent { time: 0.0, track: 0, event: NoteEvent::NoteOn { key: 60, velocity: 100 } },
            ScheduledEvent { time: 1.0, track: 0, event: NoteEvent::NoteOff { key: 60 } },
        ];
        // Stop() -> seek(0.0) -> Play() 不能丢掉 t=0 的音符。
        assert_eq!(events_after(&events, 0.0), 0);
    }

    #[test]
    fn seek_between_events_skips_earlier() {
        let events = vec![
            ScheduledEvent { time: 1.0, track: 0, event: NoteEvent::NoteOn { key: 60, velocity: 100 } },
            ScheduledEvent { time: 2.0, track: 0, event: NoteEvent::NoteOff { key: 60 } },
        ];
        assert_eq!(events_after(&events, 0.5), 0);
        assert_eq!(events_after(&events, 1.0 + 1e-9), 1);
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
