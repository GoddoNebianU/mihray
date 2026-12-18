//! UI 是唯一生产者，音频回调独占播放状态和合成器。
//! UI 可以将多次编辑追加到未处理的批次；回调只在块边界接收一次。
use super::*;
use crossbeam_queue::ArrayQueue;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

type Channels = [Option<ChannelState>; 16];

enum Command {
    Schedule(Vec<ScheduledEvent>, f64),
    Soundfont(Synth),
    Mix(Box<Channels>),
    Preview(PreviewCommand),
    Play,
    Pause,
    Stop,
    Seek(f64),
    Loop(bool),
}

pub(super) struct Bridge {
    pending: ArrayQueue<Vec<Command>>,
    retired: ArrayQueue<Vec<Command>>,
    position: AtomicU64,
    playing: AtomicBool,
    samples: AtomicU64,
}

impl Default for Bridge {
    fn default() -> Self {
        Self {
            pending: ArrayQueue::new(1),
            // 一个批次可能正在被回调使用，另一个可能已经发布。
            retired: ArrayQueue::new(2),
            position: AtomicU64::new(0),
            playing: AtomicBool::new(false),
            samples: AtomicU64::new(0),
        }
    }
}

impl Bridge {
    fn publish(&self, commands: impl IntoIterator<Item = Command>) {
        let mut batch = self.pending.pop();
        while let Some(mut old) = self.retired.pop() {
            // 在 UI 线程释放旧音源、事件和通道表。
            old.clear();
            if batch.is_none() {
                batch = Some(old);
            }
        }
        let mut batch = batch.unwrap_or_default();
        batch.extend(commands);
        assert!(self.pending.push(batch).is_ok());
    }

    fn receive(&self, mut apply: impl FnMut(&mut Command)) {
        if let Some(mut batch) = self.pending.pop() {
            for command in &mut batch {
                apply(command);
            }
            // 只有 UI 能发布新批次，每次发布前均回收已完成的批次。
            assert!(self.retired.push(batch).is_ok());
        }
    }

    pub(super) fn begin(&self, state: &mut State, synth: &mut Synth) {
        self.receive(|cmd| state.apply(synth, cmd));
        state.flush_preview(synth);
    }

    pub(super) fn report(&self, state: &State) {
        self.position
            .store(state.position.to_bits(), Ordering::Relaxed);
        self.playing.store(state.playing, Ordering::Relaxed);
        self.samples
            .store(state.rendered_samples, Ordering::Relaxed);
    }
}

fn mix(channels: &[ChannelState]) -> Command {
    let mut next = Box::new([None; 16]);
    for channel in channels {
        next[usize::from(channel.channel.min(15))] = Some(*channel);
    }
    Command::Mix(next)
}

impl State {
    fn flush_preview(&mut self, synth: &Synth) {
        self.previews
            .dispatch_pending(self.rendered_samples, |action| match action {
                PreviewAction::NoteOn {
                    channel,
                    key,
                    velocity,
                } => synth.dispatch(channel.into(), &NoteEvent::NoteOn { key, velocity }),
                PreviewAction::NoteOff { channel, key } => {
                    synth.dispatch(channel.into(), &NoteEvent::NoteOff { key })
                }
            });
    }

    fn reset_voices(&mut self, synth: &Synth) {
        self.next_event = events_after(&self.events, self.position);
        self.previews.clear();
        synth.all_sounds_off(None);
    }

    fn apply(&mut self, synth: &mut Synth, command: &mut Command) {
        match command {
            Command::Schedule(events, duration) => {
                std::mem::swap(&mut self.events, events);
                self.duration = *duration;
                self.position = self.position.min(*duration);
                if *duration <= 0. {
                    self.playing = false;
                }
                self.reset_voices(synth);
            }
            Command::Soundfont(new) => {
                std::mem::swap(synth, new);
                self.channels = [None; 16];
                self.previews.clear();
            }
            Command::Mix(next) => {
                let actions = plan_channel_actions(&self.channels, next);
                self.channels = **next;
                for slot in 0..16 {
                    if let Some(program) = actions.program[slot] {
                        synth.program(slot, program);
                    }
                    if let Some(volume) = actions.volume[slot] {
                        synth.cc(slot, 7, volume);
                    }
                    if let Some(pan) = actions.pan[slot] {
                        synth.cc(slot, 10, pan);
                    }
                    if actions.silence[slot] {
                        synth.all_sounds_off(Some(slot));
                    }
                }
            }
            Command::Preview(preview) => {
                self.previews.commands.push(*preview);
                self.flush_preview(synth);
            }
            Command::Play => {
                if self.position >= self.duration {
                    self.position = 0.;
                    self.next_event = 0;
                }
                self.playing = self.duration > 0.;
            }
            Command::Pause | Command::Stop => {
                self.playing = false;
                if matches!(command, Command::Stop) {
                    self.position = 0.;
                }
                self.reset_voices(synth);
            }
            Command::Seek(position) => {
                self.position = position.clamp(0., self.duration);
                self.reset_voices(synth);
            }
            Command::Loop(enabled) => self.loop_playback = *enabled,
        }
    }
}

impl Engine {
    pub fn set_schedule(
        &self,
        events: Vec<ScheduledEvent>,
        duration: f64,
        channels: Vec<ChannelState>,
    ) {
        self.duration.set(duration);
        self.bridge
            .publish([Command::Schedule(events, duration), mix(&channels)]);
    }

    pub fn reload_soundfont(&self, path: &Path, channels: &[ChannelState]) -> Result<(), String> {
        let synth = Synth::new(self.sample_rate)?;
        synth.load_soundfont(path)?;
        self.bridge
            .publish([Command::Soundfont(synth), mix(channels)]);
        Ok(())
    }

    fn preview(&self, channel: u8, key: u8, velocity: u8, deadline: u64) {
        self.bridge.publish([Command::Preview(PreviewCommand::On {
            channel: channel.min(15),
            key: key.min(127),
            velocity: velocity.clamp(1, 127),
            deadline,
        })]);
    }

    pub fn preview_on(&self, channel: u8, key: u8, velocity: u8, duration: f64) {
        let frames = if duration.is_finite() {
            (duration * self.sample_rate).ceil() as u64
        } else {
            0
        };
        self.preview(
            channel,
            key,
            velocity,
            self.bridge
                .samples
                .load(Ordering::Relaxed)
                .saturating_add(frames),
        );
    }
    pub fn preview_hold(&self, channel: u8, key: u8, velocity: u8) {
        self.preview(channel, key, velocity, u64::MAX);
    }
    pub fn preview_off(&self, channel: u8, key: u8) {
        self.bridge.publish([Command::Preview(PreviewCommand::Off {
            channel: channel.min(15),
            key: key.min(127),
        })]);
    }
    pub fn preview_cancel_all(&self) {
        self.bridge
            .publish([Command::Preview(PreviewCommand::CancelAll)]);
    }
    pub fn play(&self) {
        self.bridge.publish([Command::Play]);
    }
    pub fn pause(&self) {
        self.bridge.publish([Command::Pause]);
    }
    pub fn stop(&self) {
        self.bridge.publish([Command::Stop]);
    }
    pub fn toggle(&self) {
        if self.is_playing() {
            self.pause()
        } else {
            self.play()
        }
    }
    pub fn seek(&self, position: f64) {
        self.bridge.publish([Command::Seek(position)]);
    }
    pub fn set_loop(&self, enabled: bool) {
        self.bridge.publish([Command::Loop(enabled)]);
    }
    pub fn is_playing(&self) -> bool {
        self.bridge.playing.load(Ordering::Relaxed)
    }
    pub fn position(&self) -> f64 {
        f64::from_bits(self.bridge.position.load(Ordering::Relaxed))
    }
    pub fn duration(&self) -> f64 {
        self.duration.get()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concurrent_batches_preserve_order_and_recycle_off_thread() {
        let bridge = Bridge::default();
        const COUNT: usize = 50_000;
        std::thread::scope(|scope| {
            let producer = scope.spawn(|| {
                for i in 0..COUNT {
                    bridge.publish([Command::Seek(i as f64)]);
                }
            });
            let mut count = 0;
            while !producer.is_finished() || !bridge.pending.is_empty() {
                bridge.receive(|cmd| {
                    let Command::Seek(position) = cmd else {
                        unreachable!()
                    };
                    assert_eq!(*position, count as f64);
                    count += 1;
                });
                std::thread::yield_now();
            }
            producer.join().unwrap();
            assert_eq!(count, COUNT);
            assert!(!bridge.retired.is_empty());
        });
    }

    #[test]
    fn short_loop_uses_remainder_of_block_and_stop_resets_cursor() {
        let bridge = Bridge::default();
        let mut state = State::default();
        let mut synth = Synth::new(48000.).unwrap();
        bridge.publish([
            Command::Schedule(vec![], 100. / 48000.),
            Command::Loop(true),
            Command::Play,
        ]);
        bridge.begin(&mut state, &mut synth);
        state.render(&synth, 48000., &mut [0.; 225], &mut [0.; 225]);
        assert!(state.playing);
        assert_eq!(state.position, 25. / 48000.);
        bridge.publish([Command::Stop]);
        bridge.begin(&mut state, &mut synth);
        assert!(!state.playing);
        assert_eq!(state.position, 0.);
        assert_eq!(state.rendered_samples, 225);
    }
}
