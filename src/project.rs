use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

pub const DEFAULT_SOUNDFONT: &str = "/usr/share/soundfonts/FluidR3_GM.sf2";
pub const MAX_TRACKS: usize = 16;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Project {
    /// GM SoundFont 路径。相对路径按工程目录解析。
    pub soundfont: String,
    /// 播放到末尾后回到开头。
    pub loop_playback: bool,
    pub tracks: Vec<Track>,
}

impl Default for Project {
    fn default() -> Self {
        Self {
            soundfont: DEFAULT_SOUNDFONT.to_owned(),
            loop_playback: false,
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
    pub scenes: Vec<Scene>,
}

impl Default for Track {
    fn default() -> Self {
        Self {
            name: "Track".to_owned(),
            program: 0,
            volume: 0.8,
            muted: false,
            scenes: Vec::new(),
        }
    }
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
}

pub fn fingerprint(path: &Path) -> Option<Fingerprint> {
    let meta = fs::metadata(path).ok()?;
    let modified_ns = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_nanos();
    Some(Fingerprint {
        modified_ns,
        len: meta.len(),
    })
}

pub fn load(path: &Path) -> Result<Project, String> {
    let text = fs::read_to_string(path)
        .map_err(|e| format!("读取工程 {} 失败: {e}", path.display()))?;
    serde_json::from_str(&text)
        .map_err(|e| format!("解析工程 {} 失败: {e}", path.display()))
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

/// 生成工程 `midi/` 目录下唯一的场景文件相对路径。
/// `attempt` 为 0 时使用基名，大于 0 时追加 `_{attempt + 1}` 后缀以避免冲突。
#[allow(dead_code)]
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
            tracks: vec![Track {
                name: "Drums".to_owned(),
                program: 10,
                volume: 0.5,
                muted: true,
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
        assert_eq!(project.tracks[0].program, 0);
        assert!((project.tracks[0].volume - 0.8).abs() < f32::EPSILON);
        assert!(project.tracks[0].scenes.is_empty());
    }
}
