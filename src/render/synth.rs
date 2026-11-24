use super::{Plan, MAX_BLOCK};
use crate::midi::NoteEvent;
use crate::project;
use std::ffi::{c_char, c_int, c_void, CString};
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

mod ffi {
    use std::ffi::{c_char, c_double, c_int, c_void};

    #[link(name = "fluidsynth")]
    unsafe extern "C" {
        pub fn fluid_audio_driver_register(drivers: *const *const c_char) -> c_int;
        pub fn new_fluid_settings() -> *mut c_void;
        pub fn delete_fluid_settings(settings: *mut c_void);
        pub fn fluid_settings_setnum(
            settings: *mut c_void,
            name: *const c_char,
            value: c_double,
        ) -> c_int;
        pub fn new_fluid_synth(settings: *mut c_void) -> *mut c_void;
        pub fn delete_fluid_synth(synth: *mut c_void);
        pub fn fluid_synth_sfload(
            synth: *mut c_void,
            path: *const c_char,
            reset_presets: c_int,
        ) -> c_int;
        pub fn fluid_synth_program_change(
            synth: *mut c_void,
            channel: c_int,
            program: c_int,
        ) -> c_int;
        pub fn fluid_synth_noteon(
            synth: *mut c_void,
            channel: c_int,
            key: c_int,
            velocity: c_int,
        ) -> c_int;
        pub fn fluid_synth_noteoff(synth: *mut c_void, channel: c_int, key: c_int) -> c_int;
        pub fn fluid_synth_cc(
            synth: *mut c_void,
            channel: c_int,
            controller: c_int,
            value: c_int,
        ) -> c_int;
        pub fn fluid_synth_all_notes_off(synth: *mut c_void, channel: c_int) -> c_int;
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

/// FluidSynth 不复制 settings，synth 使用期间必须保持其存活。
struct Synth {
    settings: *mut c_void,
    ptr: *mut c_void,
}

impl Synth {
    fn new(sample_rate: f64) -> Result<Self, String> {
        unsafe {
            // 离线渲染不需要任何 FluidSynth 音频驱动；清空驱动表可避免 headless 环境
            // 探测 ALSA/JACK 造成的长时间阻塞和 stderr 噪声。cpal 仍负责 GUI 实时播放。
            let drivers: [*const c_char; 1] = [std::ptr::null()];
            ffi::fluid_audio_driver_register(drivers.as_ptr());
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
            ffi::fluid_synth_cc(
                self.ptr,
                channel as c_int,
                controller as c_int,
                value as c_int,
            );
        }
    }

    fn all_notes_off(&self, channel: usize) {
        unsafe {
            ffi::fluid_synth_all_notes_off(self.ptr, channel as c_int);
        }
    }

    fn dispatch(&self, channel: usize, event: &NoteEvent) {
        let chan = channel as c_int;
        match *event {
            NoteEvent::NoteOn { key, velocity } => unsafe {
                ffi::fluid_synth_noteon(self.ptr, chan, key as c_int, velocity as c_int);
            },
            NoteEvent::NoteOff { key } => unsafe {
                ffi::fluid_synth_noteoff(self.ptr, chan, key as c_int);
            },
            NoteEvent::ControlChange { controller, value } => {
                self.cc(channel, controller, value);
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

pub(super) fn render_to_wav(plan: &Plan, output: &Path) -> Result<u64, String> {
    let total_frames = plan.musical_frames + plan.tail_frames;
    let data_len = total_frames
        .checked_mul(4)
        .filter(|len| *len <= u64::from(u32::MAX) && 36 + len <= u64::from(u32::MAX))
        .ok_or_else(|| "导出数据过大（超过 WAV 4 GiB 限制）".to_owned())?;
    let data_len = data_len as u32;

    let synth = Synth::new(f64::from(plan.sample_rate))?;
    synth.load_soundfont(&plan.soundfont)?;

    project::ensure_parent_dir(output)?;
    let file = File::create(output)
        .map_err(|error| format!("创建 {} 失败: {error}", output.display()))?;
    let mut writer = BufWriter::new(file);
    write_wav_header(&mut writer, plan.sample_rate, data_len)?;

    for (channel, track) in plan.tracks.iter().take(16).enumerate() {
        synth.program(channel, track.program.min(127));
        let volume = (track.volume.clamp(0.0, 1.0) * 127.0).round() as u8;
        synth.cc(channel, 7, volume);
    }

    let sample_rate = f64::from(plan.sample_rate);
    let mut left = vec![0.0f32; MAX_BLOCK];
    let mut right = vec![0.0f32; MAX_BLOCK];
    let mut next_event = plan.events.partition_point(|event| event.time < plan.start);
    let mut rendered = 0u64;

    while rendered < plan.musical_frames {
        let frames = usize::try_from(plan.musical_frames - rendered)
            .unwrap_or(MAX_BLOCK)
            .min(MAX_BLOCK);
        let block_end = plan.start + (rendered + frames as u64) as f64 / sample_rate;
        let limit = block_end.min(plan.end);
        while next_event < plan.events.len() && plan.events[next_event].time < limit {
            let scheduled = &plan.events[next_event];
            let muted = plan
                .tracks
                .get(scheduled.track)
                .is_some_and(|track| track.muted);
            if scheduled.track < 16 && !muted {
                synth.dispatch(scheduled.track, &scheduled.event);
            }
            next_event += 1;
        }
        synth.render(frames, &mut left[..frames], &mut right[..frames]);
        write_samples(&mut writer, &left[..frames], &right[..frames])?;
        rendered += frames as u64;
    }

    // 乐段之后释放所有音符，让尾音自然衰减；不再触发新事件。
    for channel in 0..16 {
        synth.cc(channel, 64, 0);
        synth.all_notes_off(channel);
    }
    let mut tail_rendered = 0u64;
    while tail_rendered < plan.tail_frames {
        let frames = usize::try_from(plan.tail_frames - tail_rendered)
            .unwrap_or(MAX_BLOCK)
            .min(MAX_BLOCK);
        synth.render(frames, &mut left[..frames], &mut right[..frames]);
        write_samples(&mut writer, &left[..frames], &right[..frames])?;
        tail_rendered += frames as u64;
    }

    writer
        .flush()
        .map_err(|error| format!("写入 {} 失败: {error}", output.display()))?;
    Ok(total_frames)
}

fn write_wav_header<W: Write>(
    writer: &mut W,
    sample_rate: u32,
    data_len: u32,
) -> Result<(), String> {
    let write = |writer: &mut W, bytes: &[u8]| -> Result<(), String> {
        writer
            .write_all(bytes)
            .map_err(|error| format!("写入 WAV 失败: {error}"))
    };
    write(writer, b"RIFF")?;
    write(writer, &(36 + data_len).to_le_bytes())?;
    write(writer, b"WAVEfmt ")?;
    write(writer, &16u32.to_le_bytes())?;
    write(writer, &1u16.to_le_bytes())?;
    write(writer, &2u16.to_le_bytes())?;
    write(writer, &sample_rate.to_le_bytes())?;
    write(writer, &(sample_rate * 4).to_le_bytes())?;
    write(writer, &4u16.to_le_bytes())?;
    write(writer, &16u16.to_le_bytes())?;
    write(writer, b"data")?;
    write(writer, &data_len.to_le_bytes())
}

fn write_samples<W: Write>(
    writer: &mut W,
    left: &[f32],
    right: &[f32],
) -> Result<(), String> {
    let mut buffer = Vec::with_capacity(left.len() * 4);
    for (&left_sample, &right_sample) in left.iter().zip(right.iter()) {
        buffer.extend_from_slice(&to_pcm(left_sample).to_le_bytes());
        buffer.extend_from_slice(&to_pcm(right_sample).to_le_bytes());
    }
    writer
        .write_all(&buffer)
        .map_err(|error| format!("写入 WAV 失败: {error}"))
}

fn to_pcm(sample: f32) -> i16 {
    (sample.clamp(-1.0, 1.0) * 32767.0) as i16
}
