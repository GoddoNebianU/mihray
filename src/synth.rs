//! 实时播放和离线导出共用的 FluidSynth 接口。
use crate::midi::NoteEvent;
use std::ffi::{c_int, c_void, CString};
use std::path::Path;
use std::sync::Once;

mod ffi {
    use std::ffi::{c_char, c_double, c_int, c_void};

    #[link(name = "fluidsynth")]
    unsafe extern "C" {
        pub fn fluid_audio_driver_register(drivers: *const *const c_char) -> c_int;
        pub fn fluid_synth_all_notes_off(synth: *mut c_void, channel: c_int) -> c_int;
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
        pub fn fluid_synth_program_change(synth: *mut c_void, chan: c_int, program: c_int)
            -> c_int;
        pub fn fluid_synth_noteon(synth: *mut c_void, chan: c_int, key: c_int, vel: c_int)
            -> c_int;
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

// 句柄随所有者移动到音频线程，回收后移回 UI 线程；不允许并发共享。
unsafe impl Send for Synth {}

impl Synth {
    pub fn new(sample_rate: f64) -> Result<Self, String> {
        // GUI 通过 CPAL 输出，离线导出直接读取 PCM。首次创建 settings 前
        // 关闭原生驱动探测，避免并发修改 FluidSynth 的全局驱动表。
        static INIT: Once = Once::new();
        INIT.call_once(|| unsafe {
            ffi::fluid_audio_driver_register([std::ptr::null()].as_ptr());
        });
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

    pub fn load_soundfont(&self, path: &Path) -> Result<(), String> {
        let path = CString::new(path.to_string_lossy().as_bytes())
            .map_err(|_| format!("SoundFont 路径含 NUL: {}", path.display()))?;
        let id = unsafe { ffi::fluid_synth_sfload(self.ptr, path.as_ptr(), 1) };
        if id < 0 {
            Err(format!("加载 SoundFont {} 失败", path.to_string_lossy()))
        } else {
            Ok(())
        }
    }

    pub fn program(&self, channel: usize, program: u8) {
        unsafe {
            ffi::fluid_synth_program_change(self.ptr, channel as c_int, program as c_int);
        }
    }

    pub fn cc(&self, channel: usize, controller: u8, value: u8) {
        unsafe {
            ffi::fluid_synth_cc(
                self.ptr,
                channel as c_int,
                controller as c_int,
                value as c_int,
            );
        }
    }

    pub fn all_notes_off(&self, channel: usize) {
        unsafe {
            ffi::fluid_synth_all_notes_off(self.ptr, channel as c_int);
        }
    }

    pub fn dispatch(&self, channel: usize, event: &NoteEvent) {
        match *event {
            NoteEvent::NoteOn { key, velocity } => unsafe {
                ffi::fluid_synth_noteon(
                    self.ptr,
                    channel as c_int,
                    key as c_int,
                    velocity as c_int,
                );
            },
            NoteEvent::NoteOff { key } => unsafe {
                ffi::fluid_synth_noteoff(self.ptr, channel as c_int, key as c_int);
            },
            NoteEvent::ControlChange { controller, value } => self.cc(channel, controller, value),
        }
    }

    pub fn all_sounds_off(&self, channel: Option<usize>) {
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

    /// 只消费半开时间区间内的事件。每次先合成事件之前的帧，再改变声部。
    pub fn render_scheduled(
        &self,
        events: &[crate::arrangement::ScheduledEvent],
        time: std::ops::Range<f64>,
        sample_rate: f64,
        left: &mut [f32],
        right: &mut [f32],
    ) -> usize {
        assert_eq!(left.len(), right.len());
        let count = events.partition_point(|event| event.time < time.end);
        let mut cursor = 0;
        for event in &events[..count] {
            let offset = ((event.time - time.start) * sample_rate).round() as usize;
            let next = offset.clamp(cursor, left.len());
            self.render(&mut left[cursor..next], &mut right[cursor..next]);
            self.dispatch(usize::from(event.channel.min(15)), &event.event);
            cursor = next;
        }
        self.render(&mut left[cursor..], &mut right[cursor..]);
        count
    }

    pub fn render(&self, left: &mut [f32], right: &mut [f32]) {
        assert_eq!(left.len(), right.len(), "左右声道长度不一致");
        let frames = c_int::try_from(left.len()).expect("音频块过大");
        if frames == 0 {
            return;
        }
        unsafe {
            ffi::fluid_synth_write_float(
                self.ptr,
                frames,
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

pub fn volume_cc(volume: f32) -> u8 {
    (volume.clamp(0.0, 1.0) * 127.0).round() as u8
}

pub fn pan_cc(pan: f32) -> u8 {
    (((pan.clamp(-1.0, 1.0) + 1.0) * 0.5) * 127.0).round() as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixer_values_clamp_and_round_to_midi() {
        assert_eq!([-1., 0.5, 2.].map(volume_cc), [0, 64, 127]);
        assert_eq!([-2., 0., 2.].map(pan_cc), [0, 64, 127]);
    }

    #[test]
    #[should_panic(expected = "左右声道长度不一致")]
    fn rejects_mismatched_buffers_before_rendering() {
        let synth = Synth::new(44100.0).unwrap();
        synth.render(&mut [0.0; 2], &mut [0.0; 1]);
    }
}
