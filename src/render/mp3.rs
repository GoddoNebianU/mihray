use super::synth::render_to_wav;
use super::{file_len, ExportOptions, Plan};
use std::path::Path;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

pub(super) fn render_mp3(plan: &Plan, options: &ExportOptions) -> Result<u64, String> {
    let parent = options
        .output
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let temp = parent.join(format!(
        ".mihray-export-{}-{}.wav",
        std::process::id(),
        nanos
    ));

    let frames = match render_to_wav(plan, &temp) {
        Ok(frames) => frames,
        Err(error) => {
            let _ = std::fs::remove_file(&temp);
            return Err(error);
        }
    };

    let result = Command::new("ffmpeg")
        .arg("-hide_banner")
        .arg("-loglevel")
        .arg("error")
        .arg("-y")
        .arg("-i")
        .arg(&temp)
        .arg("-codec:a")
        .arg("libmp3lame")
        .arg("-q:a")
        .arg("2")
        .arg(&options.output)
        .output();

    let _ = std::fs::remove_file(&temp);

    match result {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            Err("需要 ffmpeg 才能导出 MP3（未找到 ffmpeg）".to_owned())
        }
        Err(error) => Err(format!("运行 ffmpeg 失败: {error}")),
        Ok(output) if !output.status.success() => Err(format!(
            "ffmpeg 导出失败: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )),
        Ok(_) => {
            let len = file_len(&options.output)?;
            if len == 0 {
                return Err("ffmpeg 未生成输出文件".to_owned());
            }
            Ok(frames)
        }
    }
}
