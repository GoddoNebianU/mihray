use super::{Plan, MAX_BLOCK};
use crate::project;
use crate::synth::{pan_cc, volume_cc, Synth};
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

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
    let file =
        File::create(output).map_err(|error| format!("创建 {} 失败: {error}", output.display()))?;
    let mut writer = BufWriter::new(file);
    write_wav_header(&mut writer, plan.sample_rate, data_len)?;

    for settings in plan.channels.iter().take(16) {
        let channel = usize::from(settings.midi_channel.min(15));
        synth.program(channel, settings.program.min(127));
        synth.cc(channel, 7, volume_cc(settings.volume));
        synth.cc(channel, 10, pan_cc(settings.pan));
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
        let start = plan.start + rendered as f64 / sample_rate;
        next_event += synth.render_scheduled(
            &plan.events[next_event..],
            start..limit,
            sample_rate,
            &mut left[..frames],
            &mut right[..frames],
        );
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
        synth.render(&mut left[..frames], &mut right[..frames]);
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

fn write_samples<W: Write>(writer: &mut W, left: &[f32], right: &[f32]) -> Result<(), String> {
    let mut buffer = [0u8; MAX_BLOCK * 4];
    let buffer = &mut buffer[..left.len() * 4];
    for (frame, (&left_sample, &right_sample)) in buffer
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(left.iter().zip(right))
    {
        frame[..2].copy_from_slice(&to_pcm(left_sample).to_le_bytes());
        frame[2..].copy_from_slice(&to_pcm(right_sample).to_le_bytes());
    }
    writer
        .write_all(buffer)
        .map_err(|error| format!("写入 WAV 失败: {error}"))
}

fn to_pcm(sample: f32) -> i16 {
    (sample.clamp(-1.0, 1.0) * 32767.0) as i16
}
