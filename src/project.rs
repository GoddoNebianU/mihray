use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, UNIX_EPOCH};

pub const DEFAULT_SOUNDFONT: &str = "/usr/share/soundfonts/FluidR3_GM.sf2";
pub const MAX_TRACKS: usize = 16;

/// 工程 transport 的默认速度（BPM）。
pub const DEFAULT_BPM: f64 = 120.0;
/// 工程调号的默认值。
pub const DEFAULT_KEY: &str = "C";

/// 支持的调号白名单（大调 + 小调），与 ScoreScript 保持一致。
pub const KEY_SIGNATURES: [&str; 30] = [
    "Cb", "Gb", "Db", "Ab", "Eb", "Bb", "F", "C", "G", "D", "A", "E", "B", "F#", "C#", "Abm",
    "Ebm", "Bbm", "Fm", "Cm", "Gm", "Dm", "Am", "Em", "Bm", "F#m", "C#m", "G#m", "D#m", "A#m",
];

pub fn is_valid_key(name: &str) -> bool {
    KEY_SIGNATURES.contains(&name)
}

/// 调号 -> (升降号数量, 是否小调)。负数表示降号。
pub fn key_signature(name: &str) -> Option<(i8, bool)> {
    let signature = match name {
        "Cb" => (-7, false),
        "Gb" => (-6, false),
        "Db" => (-5, false),
        "Ab" => (-4, false),
        "Eb" => (-3, false),
        "Bb" => (-2, false),
        "F" => (-1, false),
        "C" => (0, false),
        "G" => (1, false),
        "D" => (2, false),
        "A" => (3, false),
        "E" => (4, false),
        "B" => (5, false),
        "F#" => (6, false),
        "C#" => (7, false),
        "Abm" => (-7, true),
        "Ebm" => (-6, true),
        "Bbm" => (-5, true),
        "Fm" => (-4, true),
        "Cm" => (-3, true),
        "Gm" => (-2, true),
        "Dm" => (-1, true),
        "Am" => (0, true),
        "Em" => (1, true),
        "Bm" => (2, true),
        "F#m" => (3, true),
        "C#m" => (4, true),
        "G#m" => (5, true),
        "D#m" => (6, true),
        "A#m" => (7, true),
        _ => return None,
    };
    Some(signature)
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Project {
    /// GM SoundFont 路径。相对路径按工程目录解析。
    pub soundfont: String,
    /// 播放到末尾后回到开头。
    pub loop_playback: bool,
    /// 工程 transport 速度，单位 BPM；播放/渲染的唯一时间权威。
    pub bpm: f64,
    /// 工程调号，见 [`KEY_SIGNATURES`]。
    pub key: String,
    pub tracks: Vec<Track>,
}

impl Default for Project {
    fn default() -> Self {
        Self {
            soundfont: DEFAULT_SOUNDFONT.to_owned(),
            loop_playback: false,
            bpm: DEFAULT_BPM,
            key: DEFAULT_KEY.to_owned(),
            tracks: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Track {
    pub name: String,
    /// GM program 编号，0..=127（界面显示为 1..=128）。
    pub program: u8,
    /// 0.0..=1.0，通过 CC7 控制轨道音量。
    pub volume: f32,
    pub muted: bool,
    /// 独奏；任意轨道 solo 时，未 solo 的轨道都不发声。
    pub solo: bool,
    /// 稳定的 MIDI 通道 0..=15。`None` 表示沿用旧的“通道 = 轨道索引”行为。
    pub channel: Option<u8>,
    pub scenes: Vec<Scene>,
}

impl Track {
    /// 稳定通道：显式 `channel` 优先，否则回退到轨道索引并夹到 0..=15。
    pub fn effective_channel(&self, index: usize) -> u8 {
        match self.channel {
            Some(channel) => channel.min(15),
            None => (index.min(15)) as u8,
        }
    }
}

impl Default for Track {
    fn default() -> Self {
        Self {
            name: "Track".to_owned(),
            program: 0,
            volume: 0.8,
            muted: false,
            solo: false,
            channel: None,
            scenes: Vec::new(),
        }
    }
}

/// 轨道是否可听：未静音，且在没有 solo 时全部可听、有 solo 时只有 solo 可听。
/// MIDI channel 9 is the GM drum channel: programs above 8 select no valid kit.
/// Engine and offline render must clamp identically.
pub fn clamp_program_for_channel(channel: u8, program: u8) -> u8 {
    let program = program.min(127);
    if channel == 9 {
        program.min(8)
    } else {
        program
    }
}

pub fn is_track_audible(tracks: &[Track], index: usize) -> bool {
    let Some(track) = tracks.get(index) else {
        return false;
    };
    let any_solo = tracks.iter().any(|track| track.solo);
    !track.muted && (!any_solo || track.solo)
}

/// 为缺失通道的轨道分配稳定的 0..=15 通道。
///
/// 唯一显式通道保持不变，因此删除轨道不会让其他轨道被“换乐器”；重复或越界的
/// 显式通道视为缺失。缺失通道优先使用轨道索引（保留旧工程“轨道 9 = 鼓通道 9”
/// 的语义），被占用时取最小空闲通道。
pub fn normalize_channels(project: &mut Project) {
    let mut used = [false; 16];
    let mut keep: Vec<Option<u8>> = vec![None; project.tracks.len()];
    for (index, track) in project.tracks.iter().enumerate() {
        if let Some(channel) = track.channel {
            let slot = channel as usize;
            if slot < 16 && !used[slot] {
                used[slot] = true;
                keep[index] = Some(channel);
            }
        }
    }
    for (index, track) in project.tracks.iter_mut().enumerate() {
        if let Some(channel) = keep[index] {
            track.channel = Some(channel);
            continue;
        }
        let preferred = index.min(15);
        let channel = if used[preferred] {
            (0..16).find(|&channel| !used[channel]).unwrap_or(preferred)
        } else {
            preferred
        };
        used[channel] = true;
        track.channel = Some(channel as u8);
    }
}

fn normalize_settings(project: &mut Project) {
    if !project.bpm.is_finite() || project.bpm <= 0.0 {
        project.bpm = DEFAULT_BPM;
    }
    if !is_valid_key(&project.key) {
        project.key = DEFAULT_KEY.to_owned();
    }
    normalize_channels(project);
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Scene {
    pub name: String,
    /// MIDI 文件路径；相对路径按工程目录解析。
    pub file: String,
    /// 在时间线上的起始位置（秒）。
    pub start: f32,
}

impl Default for Scene {
    fn default() -> Self {
        Self {
            name: "Scene".to_owned(),
            file: String::new(),
            start: 0.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fingerprint {
    modified_ns: u128,
    len: u64,
    ino: u64,
}

pub fn fingerprint(path: &Path) -> Option<Fingerprint> {
    let meta = fs::metadata(path).ok()?;
    let modified_ns = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_nanos();
    #[cfg(unix)]
    let ino = {
        use std::os::unix::fs::MetadataExt;
        meta.ino()
    };
    #[cfg(not(unix))]
    let ino = 0;
    Some(Fingerprint {
        modified_ns,
        len: meta.len(),
        ino,
    })
}

pub fn load(path: &Path) -> Result<Project, String> {
    let text = fs::read_to_string(path)
        .map_err(|e| format!("读取工程 {} 失败: {e}", path.display()))?;
    let mut project: Project = serde_json::from_str(&text)
        .map_err(|e| format!("解析工程 {} 失败: {e}", path.display()))?;
    normalize_settings(&mut project);
    Ok(project)
}

/// 临时文件 + 原子重命名：外部编辑器不会读到半截 JSON。
pub fn save(path: &Path, project: &Project) -> Result<(), String> {
    let text = serde_json::to_string_pretty(project).map_err(|e| e.to_string())?;
    let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("project.json");
    let tmp = path.with_file_name(format!("{file_name}.tmp"));
    fs::write(&tmp, text).map_err(|e| format!("写入 {} 失败: {e}", tmp.display()))?;
    fs::rename(&tmp, path).map_err(|e| format!("替换 {} 失败: {e}", path.display()))?;
    Ok(())
}

pub fn project_dir(project_path: &Path) -> &Path {
    project_path.parent().unwrap_or_else(|| Path::new("."))
}

pub fn resolve(project_path: &Path, file: &str) -> PathBuf {
    let path = Path::new(file);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        project_dir(project_path).join(path)
    }
}

/// 工程锁文件路径，放在工程目录下，便于同目录多进程互斥。
pub fn lock_path(project_path: &Path) -> PathBuf {
    project_dir(project_path).join(".mihray.lock")
}

/// 递归创建 `path` 的父目录；父目录为空（相对文件名）时不做任何事。
pub fn ensure_parent_dir(path: &Path) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("创建目录 {} 失败: {e}", parent.display()))?;
        }
    }
    Ok(())
}

fn open_lock_file(project_path: &Path) -> Result<fs::File, String> {
    let path = lock_path(project_path);
    ensure_parent_dir(&path)?;
    fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .map_err(|e| format!("打开工程锁 {} 失败: {e}", path.display()))
}

/// 工程级互斥锁。持有期间其他进程无法取得同一工程的锁。
pub struct ProjectLock {
    file: fs::File,
}

impl ProjectLock {
    /// 阻塞直到拿到项目锁。
    pub fn acquire(project_path: &Path) -> Result<Self, String> {
        let file = open_lock_file(project_path)?;
        file.lock().map_err(|e| {
            format!(
                "锁定工程 {} 失败: {e}",
                lock_path(project_path).display()
            )
        })?;
        Ok(Self { file })
    }

    /// 非阻塞；被占用时 Ok(None)。
    pub fn try_acquire(project_path: &Path) -> Result<Option<Self>, String> {
        let file = open_lock_file(project_path)?;
        match file.try_lock() {
            Ok(()) => Ok(Some(Self { file })),
            Err(std::fs::TryLockError::WouldBlock) => Ok(None),
            Err(std::fs::TryLockError::Error(e)) => Err(format!(
                "锁定工程 {} 失败: {e}",
                lock_path(project_path).display()
            )),
        }
    }

    /// 最多等待 `timeout`；超时返回占用错误。
    pub fn acquire_timeout(project_path: &Path, timeout: Duration) -> Result<Self, String> {
        let file = open_lock_file(project_path)?;
        let start = Instant::now();
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(Self { file }),
                Err(std::fs::TryLockError::WouldBlock) => {
                    if start.elapsed() >= timeout {
                        return Err(format!(
                            "工程被占用: {}",
                            lock_path(project_path).display()
                        ));
                    }
                    std::thread::sleep(Duration::from_millis(10));
                }
                Err(std::fs::TryLockError::Error(e)) => {
                    return Err(format!(
                        "锁定工程 {} 失败: {e}",
                        lock_path(project_path).display()
                    ))
                }
            }
        }
    }
}

impl Drop for ProjectLock {
    fn drop(&mut self) {
        let _ = self.file.unlock();
    }
}

/// 生成工程 `midi/` 目录下唯一的场景文件相对路径。
/// `attempt` 为 0 时使用基名，大于 0 时追加 `_{attempt + 1}` 后缀以避免冲突。
pub fn scene_file_name(track: usize, scene: usize, attempt: usize) -> String {
    let base = format!("midi/track{:02}_scene{:02}", track + 1, scene + 1);
    if attempt == 0 {
        format!("{base}.mid")
    } else {
        format!("{base}_{}.mid", attempt + 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_preserves_relative_scene_paths() {
        let project = Project {
            soundfont: DEFAULT_SOUNDFONT.to_owned(),
            loop_playback: true,
            bpm: DEFAULT_BPM,
            key: DEFAULT_KEY.to_owned(),
            tracks: vec![Track {
                name: "Drums".to_owned(),
                program: 10,
                volume: 0.5,
                muted: true,
                solo: false,
                channel: Some(0),
                scenes: vec![Scene {
                    name: "verse".to_owned(),
                    file: "midi/drums.mid".to_owned(),
                    start: 2.5,
                }],
            }],
        };
        let dir = std::env::temp_dir().join(format!("mihray-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("project.json");
        save(&path, &project).unwrap();
        assert_eq!(load(&path).unwrap(), project);
        assert_eq!(
            resolve(&path, "midi/drums.mid"),
            dir.join("midi/drums.mid")
        );
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn scene_file_names_are_unique() {
        let names: Vec<String> = (0..=3)
            .map(|attempt| scene_file_name(0, 0, attempt))
            .collect();
        let unique: std::collections::HashSet<&String> = names.iter().collect();
        assert_eq!(unique.len(), names.len());
        for name in &names {
            assert!(name.starts_with("midi/"), "unexpected prefix: {name}");
            assert!(name.ends_with(".mid"), "unexpected suffix: {name}");
        }
        assert_eq!(names[0], "midi/track01_scene01.mid");
        assert_eq!(names[1], "midi/track01_scene01_2.mid");
        assert!(names[2].ends_with("_3.mid"));
        assert_eq!(scene_file_name(9, 11, 0), "midi/track10_scene12.mid");
    }

    #[test]
    fn missing_fields_use_defaults() {
        let project: Project = serde_json::from_str(r#"{"tracks":[{}]}"#).unwrap();
        assert_eq!(project.soundfont, DEFAULT_SOUNDFONT);
        assert_eq!(project.bpm, DEFAULT_BPM);
        assert_eq!(project.key, DEFAULT_KEY);
        assert_eq!(project.tracks[0].program, 0);
        assert!((project.tracks[0].volume - 0.8).abs() < f32::EPSILON);
        assert!(!project.tracks[0].solo);
        assert_eq!(project.tracks[0].channel, None);
        assert!(project.tracks[0].scenes.is_empty());
    }

    #[test]
    fn legacy_load_defaults_transport_fields_and_normalizes_channels() {
        let dir = unique_lock_dir("legacy-defaults");
        let path = dir.join("project.json");
        fs::write(
            &path,
            r#"{"tracks":[{"name":"A"},{"name":"B","solo":true}]}"#,
        )
        .unwrap();
        let project = load(&path).unwrap();
        assert_eq!(project.bpm, DEFAULT_BPM);
        assert_eq!(project.key, DEFAULT_KEY);
        assert_eq!(project.tracks[0].channel, Some(0));
        assert_eq!(project.tracks[1].channel, Some(1));
        assert!(project.tracks[1].solo);
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn key_signatures_cover_whitelist() {
        assert_eq!(key_signature("C"), Some((0, false)));
        assert_eq!(key_signature("F#"), Some((6, false)));
        assert_eq!(key_signature("Cm"), Some((-3, true)));
        assert_eq!(key_signature("A#m"), Some((7, true)));
        assert!(key_signature("H").is_none());
        assert!(is_valid_key("Bb"));
        assert!(!is_valid_key("bb"));
    }

    fn channel_track(name: &str) -> Track {
        Track {
            name: name.to_owned(),
            ..Track::default()
        }
    }

    #[test]
    fn normalize_channels_preserves_drum_channel_and_unique_indices() {
        let mut project = Project {
            tracks: (0..10).map(|index| channel_track(&format!("T{index}"))).collect(),
            ..Project::default()
        };
        normalize_channels(&mut project);
        let channels: Vec<u8> = project
            .tracks
            .iter()
            .map(|track| track.channel.unwrap())
            .collect();
        assert_eq!(channels, (0..10).collect::<Vec<u8>>());
        assert_eq!(project.tracks[9].effective_channel(9), 9);
    }

    #[test]
    fn normalize_channels_is_stable_across_deletion() {
        let mut project = Project {
            tracks: (0..4).map(|index| channel_track(&format!("T{index}"))).collect(),
            ..Project::default()
        };
        normalize_channels(&mut project);
        project.tracks.remove(1);
        normalize_channels(&mut project);
        let channels: Vec<u8> = project
            .tracks
            .iter()
            .map(|track| track.channel.unwrap())
            .collect();
        assert_eq!(channels, vec![0, 2, 3]);
    }

    #[test]
    fn normalize_channels_avoid_collisions_and_keep_explicit() {
        let mut second = channel_track("B");
        second.channel = Some(0);
        let mut project = Project {
            tracks: vec![channel_track("A"), second, channel_track("C")],
            ..Project::default()
        };
        normalize_channels(&mut project);
        assert_eq!(project.tracks[0].channel, Some(1));
        assert_eq!(project.tracks[1].channel, Some(0));
        assert_eq!(project.tracks[2].channel, Some(2));
    }

    #[test]
    fn normalize_channels_reassigns_duplicate_explicit_channels() {
        let mut first = channel_track("A");
        first.channel = Some(0);
        let mut duplicate = channel_track("B");
        duplicate.channel = Some(0);
        let mut third = channel_track("C");
        third.channel = Some(1);
        let mut project = Project {
            tracks: vec![first, duplicate, third],
            ..Project::default()
        };
        normalize_channels(&mut project);
        let channels: Vec<Option<u8>> = project.tracks.iter().map(|track| track.channel).collect();
        assert_eq!(channels, vec![Some(0), Some(2), Some(1)]);
        let unique: std::collections::HashSet<u8> = channels.into_iter().flatten().collect();
        assert_eq!(unique.len(), 3, "channels must stay unique");
    }

    #[test]
    fn audibility_matrix_handles_mute_and_solo() {
        let mut tracks = vec![channel_track("A"), channel_track("B"), channel_track("C")];
        assert!(is_track_audible(&tracks, 0));
        assert!(is_track_audible(&tracks, 2));

        tracks[0].muted = true;
        assert!(!is_track_audible(&tracks, 0));
        assert!(is_track_audible(&tracks, 2));

        tracks[1].solo = true;
        assert!(!is_track_audible(&tracks, 0));
        assert!(is_track_audible(&tracks, 1));
        assert!(!is_track_audible(&tracks, 2));

        tracks[1].muted = true;
        assert!(!is_track_audible(&tracks, 1));

        assert!(!is_track_audible(&tracks, 99));
    }

    fn unique_lock_dir(tag: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "mihray-lock-{}-{}-{}",
            std::process::id(),
            nanos,
            tag
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn lock_second_handle_is_busy() {
        let dir = unique_lock_dir("busy");
        let path = dir.join("project.json");
        let first = ProjectLock::acquire(&path).unwrap();
        assert!(ProjectLock::try_acquire(&path).unwrap().is_none());
        drop(first);
        assert!(ProjectLock::try_acquire(&path).unwrap().is_some());
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn lock_timeout_reports_busy() {
        let dir = unique_lock_dir("timeout");
        let path = dir.join("project.json");
        let _first = ProjectLock::acquire(&path).unwrap();
        match ProjectLock::acquire_timeout(&path, std::time::Duration::from_millis(40)) {
            Ok(_) => panic!("expected busy timeout error"),
            Err(err) => assert!(err.starts_with("工程被占用"), "{err}"),
        }
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn lock_path_is_next_to_project() {
        let path = Path::new("/tmp/some-project/project.json");
        assert_eq!(
            lock_path(path),
            PathBuf::from("/tmp/some-project/.mihray.lock")
        );
    }

    #[test]
    fn fingerprint_detects_same_len_rewrite() {
        let dir = unique_lock_dir("fingerprint");
        let path = dir.join("project.json");
        let project = Project::default();
        save(&path, &project).unwrap();
        let first = fingerprint(&path).unwrap();
        save(&path, &project).unwrap();
        let second = fingerprint(&path).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if fs::metadata(&path).unwrap().ino() != 0 {
                assert_ne!(first, second);
            }
        }
        #[cfg(not(unix))]
        assert_ne!(first, second);
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn ensure_parent_dir_creates_nested_dirs() {
        let dir = unique_lock_dir("parent");
        let nested = dir.join("a/b/c");
        let file = nested.join("x.mid");
        ensure_parent_dir(&file).unwrap();
        assert!(nested.is_dir());
        fs::remove_dir_all(dir).ok();
    }
}
