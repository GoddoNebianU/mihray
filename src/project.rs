use serde::{Deserialize, Deserializer, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant, UNIX_EPOCH};

pub const DEFAULT_SOUNDFONT: &str = "/usr/share/soundfonts/FluidR3_GM.sf2";
/// 每个工程最多使用 16 个 MIDI 通道。
pub const MAX_CHANNELS: usize = 16;

/// 工程 transport 的默认速度（BPM）。
pub const DEFAULT_BPM: f64 = 120.0;
/// 工程调号的默认值。
pub const DEFAULT_KEY: &str = "C";

/// 工程文件格式版本；2 是 FL Studio 风格的通道 / pattern / clip 模型。
pub const PROJECT_VERSION: u32 = 2;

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

/// 每个 MIDI 通道的发音法。gate 决定音符实际发声长度相对其记谱长度的比例。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Articulation {
    #[default]
    Sustain,
    Staccato,
    Spiccato,
    Tenuto,
    Marcato,
}

impl Articulation {
    /// 全部发音法，按声明顺序排列。
    pub const ALL: [Articulation; 5] = [
        Articulation::Sustain,
        Articulation::Staccato,
        Articulation::Spiccato,
        Articulation::Tenuto,
        Articulation::Marcato,
    ];

    /// 发声比例，始终位于 `(0.0, 1.0]`。
    pub fn gate(self) -> f64 {
        match self {
            Articulation::Sustain => 1.0,
            Articulation::Staccato => 0.5,
            Articulation::Spiccato => 0.3,
            Articulation::Tenuto => 0.9,
            Articulation::Marcato => 0.7,
        }
    }

    /// 用于界面展示的名称。
    pub fn label(self) -> &'static str {
        match self {
            Articulation::Sustain => "Sustain",
            Articulation::Staccato => "Staccato",
            Articulation::Spiccato => "Spiccato",
            Articulation::Tenuto => "Tenuto",
            Articulation::Marcato => "Marcato",
        }
    }

    /// 大小写不敏感的名称解析；未知名称回退到 [`Articulation::Sustain`]。
    pub fn from_name(name: &str) -> Self {
        match name.to_ascii_lowercase().as_str() {
            "staccato" => Articulation::Staccato,
            "spiccato" => Articulation::Spiccato,
            "tenuto" => Articulation::Tenuto,
            "marcato" => Articulation::Marcato,
            _ => Articulation::Sustain,
        }
    }
}

impl<'de> Deserialize<'de> for Articulation {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let name = String::deserialize(deserializer)?;
        Ok(Articulation::from_name(&name))
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Project {
    /// 工程文件格式版本，当前为 2。
    pub version: u32,
    /// GM SoundFont 路径。相对路径按工程目录解析。
    pub soundfont: String,
    /// 播放到末尾后回到开头。
    pub loop_playback: bool,
    /// 工程 transport 速度，单位 BPM；播放/渲染的唯一时间权威。
    pub bpm: f64,
    /// 工程调号，见 [`KEY_SIGNATURES`]。
    pub key: String,
    pub channels: Vec<Channel>,
    pub patterns: Vec<Pattern>,
    pub tracks: Vec<Track>,
}

impl Default for Project {
    fn default() -> Self {
        Self {
            version: PROJECT_VERSION,
            soundfont: DEFAULT_SOUNDFONT.to_owned(),
            loop_playback: false,
            bpm: DEFAULT_BPM,
            key: DEFAULT_KEY.to_owned(),
            channels: Vec::new(),
            patterns: Vec::new(),
            tracks: Vec::new(),
        }
    }
}

/// 一个独立的乐器 / MIDI 通道。轨道通过 `linked_channel` 指向它。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Channel {
    pub id: u32,
    pub name: String,
    /// 实际 MIDI 通道 0..=15。
    pub midi_channel: u8,
    /// GM program 编号，0..=127（界面显示为 1..=128）。
    pub program: u8,
    /// 0.0..=1.0，通过 CC7 控制通道音量。
    pub volume: f32,
    /// -1.0..=1.0，通过 CC10 控制通道声像。
    pub pan: f32,
    pub muted: bool,
    /// 独奏；任意通道 solo 时，未 solo 的通道都不发声。
    pub solo: bool,
    pub articulation: Articulation,
}

impl Default for Channel {
    fn default() -> Self {
        Self {
            id: 0,
            name: "Channel".to_owned(),
            midi_channel: 0,
            program: 0,
            volume: 0.8,
            pan: 0.0,
            muted: false,
            solo: false,
            articulation: Articulation::Sustain,
        }
    }
}

/// pattern 指向一个 `.mid` 文件，多个 clip 可以共享同一个 pattern。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pattern {
    pub id: u32,
    pub name: String,
    /// MIDI 文件路径；相对路径按工程目录解析。
    pub file: String,
}

impl Default for Pattern {
    fn default() -> Self {
        Self {
            id: 0,
            name: "Pattern".to_owned(),
            file: String::new(),
        }
    }
}

/// 时间线上的一条轨道 / lane；它本身不含音符，只排列 clip。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Track {
    pub id: u32,
    pub name: String,
    pub muted: bool,
    pub solo: bool,
    /// 指向 [`Channel`] 的 id；`None` 表示该轨道不驱动任何通道。
    pub linked_channel: Option<u32>,
    pub clips: Vec<Clip>,
}

impl Default for Track {
    fn default() -> Self {
        Self {
            id: 0,
            name: "Track".to_owned(),
            muted: false,
            solo: false,
            linked_channel: None,
            clips: Vec::new(),
        }
    }
}

/// pattern 在时间线上的一次摆放。`start`/`length`/`offset` 均为拍。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Clip {
    /// 引用的 pattern id。
    pub pattern: u32,
    /// 在时间线上的起始拍。
    pub start: f64,
    /// `None` 表示播放到 pattern 末尾。
    pub length: Option<f64>,
    /// 从 pattern 内部开始播放的位置（拍）。
    pub offset: f64,
    pub muted: bool,
}

impl Default for Clip {
    fn default() -> Self {
        Self {
            pattern: 0,
            start: 0.0,
            length: None,
            offset: 0.0,
            muted: false,
        }
    }
}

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

/// 读取 v2 工程。缺少 `version` 或不是 v2 的文件会被拒绝，不做自动迁移。
pub fn load(path: &Path) -> Result<Project, String> {
    let text = fs::read_to_string(path)
        .map_err(|e| format!("读取工程 {} 失败: {e}", path.display()))?;
    let value: serde_json::Value = serde_json::from_str(&text)
        .map_err(|e| format!("解析工程 {} 失败: {e}", path.display()))?;
    let version = value.get("version").and_then(serde_json::Value::as_u64);
    if version != Some(u64::from(PROJECT_VERSION)) {
        return Err(format!(
            "不支持的工程版本 {}；只接受 v{PROJECT_VERSION} 工程",
            version
                .map(|value| value.to_string())
                .unwrap_or_else(|| "缺失".to_owned())
        ));
    }
    let mut project: Project = serde_json::from_value(value)
        .map_err(|e| format!("解析工程 {} 失败: {e}", path.display()))?;
    normalize(&mut project)?;
    Ok(project)
}

/// 对工程执行与加载时相同的规范化（id、名称、MIDI 通道去重与范围钳制）。
///
/// 撤销把整份工程快照恢复到内存后，必须再次规范化：例如删除通道后新通道
/// 复用了同一个 MIDI 通道，回退就会产生重复通道号，写盘前必须修正。
pub fn normalize_project(mut project: Project) -> Result<Project, String> {
    normalize(&mut project)?;
    Ok(project)
}

/// 临时文件 + 原子重命名：外部编辑器不会读到半截 JSON。始终写出 v2 结构。
pub fn save(path: &Path, project: &Project) -> Result<(), String> {
    let mut snapshot = project.clone();
    snapshot.version = PROJECT_VERSION;
    let text = serde_json::to_string_pretty(&snapshot).map_err(|e| e.to_string())?;
    let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("project.json");
    let tmp = path.with_file_name(format!("{file_name}.tmp"));
    fs::write(&tmp, text).map_err(|e| format!("写入 {} 失败: {e}", tmp.display()))?;
    fs::rename(&tmp, path).map_err(|e| format!("替换 {} 失败: {e}", path.display()))?;
    Ok(())
}

pub fn project_dir(project_path: &Path) -> &Path {
    project_path.parent().unwrap_or_else(|| Path::new("."))
}

/// Whether a resolved pattern file is already referenced by another pattern.
pub fn pattern_referenced(
    project: &Project,
    project_path: &Path,
    target: &Path,
    skip: Option<usize>,
) -> bool {
    for (index, pattern) in project.patterns.iter().enumerate() {
        if skip == Some(index) {
            continue;
        }
        let existing = resolve(project_path, &pattern.file);
        if same_path(&existing, target) {
            return true;
        }
    }
    false
}

fn same_path(left: &Path, right: &Path) -> bool {
    match (std::fs::canonicalize(left), std::fs::canonicalize(right)) {
        (Ok(left), Ok(right)) => left == right,
        _ => normalize_path(left) == normalize_path(right),
    }
}

fn normalize_path(path: &Path) -> PathBuf {
    let mut result = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                result.pop();
            }
            other => result.push(other.as_os_str()),
        }
    }
    result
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

/// 生成工程 `midi/` 目录下唯一的 pattern 文件相对路径。
/// `attempt` 为 0 时使用基名，大于 0 时追加 `_{attempt + 1}` 后缀以避免冲突。
pub fn pattern_file_name(pattern_id: usize, attempt: usize) -> String {
    let base = format!("midi/pattern{:02}", pattern_id + 1);
    if attempt == 0 {
        format!("{base}.mid")
    } else {
        format!("{base}_{}.mid", attempt + 1)
    }
}

fn assign_unique_ids<T>(
    items: &mut [T],
    id_of: impl Fn(&T) -> u32,
    mut set_id: impl FnMut(&mut T, u32),
) {
    let mut used: HashSet<u32> = HashSet::new();
    for item in items.iter_mut() {
        let mut id = id_of(item);
        if used.contains(&id) {
            let mut candidate = 0u32;
            while used.contains(&candidate) {
                candidate = candidate.saturating_add(1);
            }
            id = candidate;
            set_id(item, id);
        }
        used.insert(id);
    }
}

fn dedupe_names<T>(
    items: &mut [T],
    name_of: impl Fn(&T) -> String,
    mut set_name: impl FnMut(&mut T, String),
) {
    let mut used: HashSet<String> = HashSet::new();
    for item in items.iter_mut() {
        let base = name_of(item);
        let mut name = base.clone();
        let mut suffix = 2;
        while used.contains(&name) {
            name = format!("{base} {suffix}");
            suffix += 1;
        }
        used.insert(name.clone());
        set_name(item, name);
    }
}

fn normalize_channel_settings(channels: &mut [Channel]) -> Result<(), String> {
    if channels.len() > MAX_CHANNELS {
        return Err(format!("通道数超过上限 {MAX_CHANNELS}"));
    }
    let mut used = [false; MAX_CHANNELS];
    for channel in channels.iter_mut() {
        let slot = channel.midi_channel as usize;
        channel.midi_channel = if slot < MAX_CHANNELS && !used[slot] {
            used[slot] = true;
            slot as u8
        } else {
            let free = (0..MAX_CHANNELS)
                .find(|&candidate| !used[candidate])
                .ok_or_else(|| format!("通道数超过上限 {MAX_CHANNELS}"))?;
            used[free] = true;
            free as u8
        };
        channel.program = clamp_program_for_channel(channel.midi_channel, channel.program);
        channel.volume = if channel.volume.is_finite() {
            channel.volume.clamp(0.0, 1.0)
        } else {
            0.8
        };
        channel.pan = if channel.pan.is_finite() {
            channel.pan.clamp(-1.0, 1.0)
        } else {
            0.0
        };
    }
    Ok(())
}

/// 规范化工程：保证 v2、id 与通道唯一、音量/声像/program 有界、名称去重、clip 合法。
/// 幂等；重复调用不会改变已经规范化的工程。
fn sanitize_bpm(bpm: Option<f64>) -> f64 {
    bpm.filter(|value| value.is_finite() && *value > 0.0)
        .unwrap_or(DEFAULT_BPM)
}

fn finite_nonneg(value: f64) -> f64 {
    if value.is_finite() {
        value.max(0.0)
    } else {
        0.0
    }
}

fn normalize(project: &mut Project) -> Result<(), String> {
    project.version = PROJECT_VERSION;
    project.bpm = sanitize_bpm(Some(project.bpm));
    if !is_valid_key(&project.key) {
        project.key = DEFAULT_KEY.to_owned();
    }
    if project.channels.len() > MAX_CHANNELS {
        return Err(format!("通道数超过上限 {MAX_CHANNELS}"));
    }

    assign_unique_ids(&mut project.channels, |channel| channel.id, |channel, id| {
        channel.id = id
    });
    assign_unique_ids(&mut project.patterns, |pattern| pattern.id, |pattern, id| {
        pattern.id = id
    });
    assign_unique_ids(&mut project.tracks, |track| track.id, |track, id| {
        track.id = id
    });

    normalize_channel_settings(&mut project.channels)?;

    dedupe_names(
        &mut project.channels,
        |channel| channel.name.clone(),
        |channel, name| channel.name = name,
    );
    dedupe_names(
        &mut project.patterns,
        |pattern| pattern.name.clone(),
        |pattern, name| pattern.name = name,
    );
    dedupe_names(
        &mut project.tracks,
        |track| track.name.clone(),
        |track, name| track.name = name,
    );

    let pattern_ids: HashSet<u32> = project.patterns.iter().map(|pattern| pattern.id).collect();
    for track in &mut project.tracks {
        track
            .clips
            .retain(|clip| pattern_ids.contains(&clip.pattern));
        for clip in &mut track.clips {
            clip.start = finite_nonneg(clip.start);
            clip.offset = finite_nonneg(clip.offset);
            clip.length = clip.length.map(finite_nonneg);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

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

    fn channel(id: u32, name: &str, midi_channel: u8) -> Channel {
        Channel {
            id,
            name: name.to_owned(),
            midi_channel,
            ..Channel::default()
        }
    }

    fn pattern(id: u32, name: &str, file: &str) -> Pattern {
        Pattern {
            id,
            name: name.to_owned(),
            file: file.to_owned(),
        }
    }

    fn track(id: u32, name: &str, channel_id: u32, clips: Vec<Clip>) -> Track {
        Track {
            id,
            name: name.to_owned(),
            linked_channel: Some(channel_id),
            clips,
            ..Track::default()
        }
    }

    fn sample_project() -> Project {
        Project {
            version: PROJECT_VERSION,
            soundfont: DEFAULT_SOUNDFONT.to_owned(),
            loop_playback: true,
            bpm: DEFAULT_BPM,
            key: DEFAULT_KEY.to_owned(),
            channels: vec![channel(0, "Piano", 0)],
            patterns: vec![pattern(0, "Verse", "midi/pattern01.mid")],
            tracks: vec![track(
                0,
                "Piano",
                0,
                vec![Clip {
                    pattern: 0,
                    start: 2.0,
                    length: None,
                    offset: 0.0,
                    muted: false,
                }],
            )],
        }
    }

    #[test]
    fn round_trip_preserves_pattern_paths() {
        let dir = unique_lock_dir("round-trip");
        let path = dir.join("project.json");
        let project = sample_project();
        save(&path, &project).unwrap();
        assert_eq!(load(&path).unwrap(), project);
        assert_eq!(
            resolve(&path, "midi/pattern01.mid"),
            dir.join("midi/pattern01.mid")
        );
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn pattern_file_names_are_unique() {
        let names: Vec<String> = (0..=3)
            .map(|attempt| pattern_file_name(0, attempt))
            .collect();
        let unique: HashSet<&String> = names.iter().collect();
        assert_eq!(unique.len(), names.len());
        for name in &names {
            assert!(name.starts_with("midi/"), "unexpected prefix: {name}");
            assert!(name.ends_with(".mid"), "unexpected suffix: {name}");
        }
        assert_eq!(names[0], "midi/pattern01.mid");
        assert_eq!(names[1], "midi/pattern01_2.mid");
        assert!(names[2].ends_with("_3.mid"));
        assert_eq!(pattern_file_name(9, 0), "midi/pattern10.mid");
    }

    #[test]
    fn missing_fields_use_defaults() {
        let dir = unique_lock_dir("missing");
        let path = dir.join("project.json");
        fs::write(&path, r#"{"version":2,"tracks":[{}]}"#).unwrap();
        let project = load(&path).unwrap();
        assert_eq!(project.version, PROJECT_VERSION);
        assert_eq!(project.soundfont, DEFAULT_SOUNDFONT);
        assert_eq!(project.bpm, DEFAULT_BPM);
        assert_eq!(project.key, DEFAULT_KEY);
        assert!(project.channels.is_empty());
        assert!(project.patterns.is_empty());
        assert_eq!(project.tracks.len(), 1);
        assert_eq!(project.tracks[0].name, "Track");
        assert_eq!(project.tracks[0].linked_channel, None);
        assert!(project.tracks[0].clips.is_empty());
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn legacy_project_is_rejected() {
        let dir = unique_lock_dir("no-legacy");
        let path = dir.join("project.json");
        for text in [
            r#"{"tracks":[{"name":"Piano","scenes":[]}]}"#,
            r#"{"version":1,"tracks":[]}"#,
        ] {
            fs::write(&path, text).unwrap();
            let error = load(&path).unwrap_err();
            assert!(error.contains("不支持的工程版本"), "{error}");
        }
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn normalize_makes_midi_channels_unique() {
        let mut project = Project {
            channels: vec![
                channel(0, "A", 0),
                channel(1, "B", 0),
                channel(2, "C", 5),
            ],
            ..Project::default()
        };
        normalize(&mut project).unwrap();
        let midi_channels: Vec<u8> = project
            .channels
            .iter()
            .map(|channel| channel.midi_channel)
            .collect();
        assert_eq!(midi_channels, vec![0, 1, 5]);
    }

    #[test]
    fn normalize_rejects_more_than_16_channels() {
        let mut project = Project {
            channels: (0..17).map(|index| channel(index, "C", 0)).collect(),
            ..Project::default()
        };
        assert!(normalize(&mut project).is_err());
    }

    #[test]
    fn normalize_clamps_drum_program_and_ranges() {
        let mut drum = channel(0, "Drums", 9);
        drum.program = 42;
        let mut melodic = channel(1, "Piano", 0);
        melodic.program = 200;
        melodic.volume = 3.0;
        melodic.pan = -9.0;
        let mut project = Project {
            channels: vec![drum, melodic],
            ..Project::default()
        };
        normalize(&mut project).unwrap();
        assert_eq!(project.channels[0].program, 8);
        assert_eq!(project.channels[1].program, 127);
        assert!((project.channels[1].volume - 1.0).abs() < f32::EPSILON);
        assert!((project.channels[1].pan + 1.0).abs() < f32::EPSILON);
    }

    #[test]
    fn normalize_project_dedupes_channels_reused_after_undo() {
        let project = Project {
            channels: vec![channel(0, "Piano", 0), channel(1, "Piano", 0)],
            ..Project::default()
        };
        let project = normalize_project(project).unwrap();
        assert_ne!(
            project.channels[0].midi_channel,
            project.channels[1].midi_channel
        );
        assert_ne!(project.channels[0].name, project.channels[1].name);
    }

    #[test]
    fn normalize_deduplicates_names_and_ids_per_namespace() {
        let mut project = Project {
            channels: vec![
                channel(0, "Piano", 0),
                channel(0, "Piano", 1),
                channel(0, "Piano", 2),
            ],
            patterns: vec![pattern(0, "P", "a.mid"), pattern(0, "P", "b.mid")],
            tracks: vec![
                track(0, "T", 0, Vec::new()),
                track(0, "T", 1, Vec::new()),
            ],
            ..Project::default()
        };
        normalize(&mut project).unwrap();
        let channel_names: Vec<&str> = project
            .channels
            .iter()
            .map(|channel| channel.name.as_str())
            .collect();
        assert_eq!(channel_names, vec!["Piano", "Piano 2", "Piano 3"]);
        let channel_ids: Vec<u32> = project.channels.iter().map(|c| c.id).collect();
        assert_eq!(channel_ids, vec![0, 1, 2]);
        let pattern_names: Vec<&str> = project
            .patterns
            .iter()
            .map(|pattern| pattern.name.as_str())
            .collect();
        assert_eq!(pattern_names, vec!["P", "P 2"]);
        let track_names: Vec<&str> = project
            .tracks
            .iter()
            .map(|track| track.name.as_str())
            .collect();
        assert_eq!(track_names, vec!["T", "T 2"]);
    }

    #[test]
    fn normalize_drops_dangling_clips_and_clamps_fields() {
        let mut project = Project {
            channels: vec![channel(0, "Piano", 0)],
            patterns: vec![pattern(0, "P", "a.mid")],
            tracks: vec![track(
                0,
                "T",
                0,
                vec![
                    Clip {
                        pattern: 99,
                        start: 0.0,
                        length: None,
                        offset: 0.0,
                        muted: false,
                    },
                    Clip {
                        pattern: 0,
                        start: -1.0,
                        length: Some(-2.0),
                        offset: -3.0,
                        muted: false,
                    },
                ],
            )],
            ..Project::default()
        };
        normalize(&mut project).unwrap();
        assert_eq!(project.tracks[0].clips.len(), 1);
        let clip = &project.tracks[0].clips[0];
        assert_eq!(clip.start, 0.0);
        assert_eq!(clip.offset, 0.0);
        assert_eq!(clip.length, Some(0.0));
    }

    #[test]
    fn articulation_gates_and_unknown_names_default_to_sustain() {
        assert_eq!(Articulation::Sustain.gate(), 1.0);
        assert_eq!(Articulation::Staccato.gate(), 0.5);
        assert_eq!(Articulation::Spiccato.gate(), 0.3);
        assert_eq!(Articulation::Tenuto.gate(), 0.9);
        assert_eq!(Articulation::Marcato.gate(), 0.7);
        assert_eq!(Articulation::from_name("STACCATO"), Articulation::Staccato);
        assert_eq!(Articulation::from_name("nope"), Articulation::Sustain);
        assert_eq!(Articulation::default(), Articulation::Sustain);
    }

    #[test]
    fn articulation_unknown_json_maps_to_sustain() {
        let parsed: Channel =
            serde_json::from_str(r#"{"articulation":"flibbertigibbet"}"#).unwrap();
        assert_eq!(parsed.articulation, Articulation::Sustain);
        let parsed: Channel = serde_json::from_str(r#"{"articulation":"tenuto"}"#).unwrap();
        assert_eq!(parsed.articulation, Articulation::Tenuto);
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
    fn pattern_path_conflicts_ignore_the_pattern_being_edited() {
        let mut project = Project::default();
        project.patterns.push(Pattern {
            id: 7,
            name: "Verse".into(),
            file: "midi/verse.mid".into(),
        });
        let path = Path::new("song/project.json");
        let target = Path::new("song/midi/../midi/verse.mid");
        assert!(pattern_referenced(&project, path, target, None));
        assert!(!pattern_referenced(&project, path, target, Some(0)));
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
