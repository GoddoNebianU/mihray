# mihray

一个用 Rust 编写的小型 FL Studio 风格数字音频工作站（DAW），自带 egui 桌面 GUI，以及一个 JSON 输入/JSON 输出、便于智能体和脚本驱动的命令行工具（CLI）。

mihray 的工程模型贴近 FL Studio 的编排工作流：最多 16 个**通道**（乐器）、任意数量的**图案**（命名的多通道 MIDI 文件）、**轨道**（播放列表泳道）以及**片段**（放置在泳道上的图案）。音符存放在图案里，并携带原始 MIDI 通道，因此一个图案可以同时容纳多个乐器，也能被多个片段复用。

GUI 负责播放音频并实时编辑音符。CLI（`mihray-cli`）直接编辑 `project.json` 和图案 `.mid` 文件，从不打开音频设备——它还能把时间线离线渲染为 WAV/MP3。

> 软件界面仅提供中文。

## 功能特性

- **编排**：基于节拍的播放列表泳道，支持拖动/裁剪片段、缩放/平移，以及带链接通道的轨道栏。
- **图案**是真正的 MIDI 文件；GUI 每 100 ms 热重载外部改动，并同步到已打开的钢琴卷帘。
- **钢琴卷帘**：按通道为音符着色，支持绘制/涂抹/选择/删除/切割工具、力度条、幽灵音符，以及按住右键的涂抹橡皮擦。
- **全应用撤销/重做**：覆盖播放列表移动、工程设置、通道条以及钢琴卷帘的音符编辑，由同一条共享历史时钟统一排序。
- **混音器**：每个通道的音色、音量、声像、静音/独奏以及奏法（`sustain`、`staccato`、`spiccato`、`tenuto`、`marcato`）。
- **离线导出**为 WAV（原生）或 MP3（经由 `ffmpeg`），并遵循静音/独奏、片段窗口和每通道奏法。
- **ScoreScript v2** 支持：使用纯 Rust 的解析器/编译器对一种紧凑的文本记谱执行 `check`、`apply` 和 `render`。
- **对智能体友好**：文档化的 CLI 语法、稳定的 JSON 输出和结构化错误码。

## 环境要求

- Rust 工具链（edition 2021）。
- **FluidSynth** 开发库和头文件（引擎和离线渲染器都会链接 `-lfluidsynth`）。在 Debian/Ubuntu 上：
  `sudo apt install libfluidsynth-dev`。
- 一个 **SoundFont**（`.sf2`）。默认路径为
  `/usr/share/soundfonts/FluidR3_GM.sf2`；`sudo apt install fluid-soundfont-gm`
  可提供该文件。
- GUI 需要音频后端（ALSA/PipeWire/PulseAudio）。CLI 不需要。
- 仅在导出 MP3 时需要带 `libmp3lame` 的 `ffmpeg`。

## 构建

```bash
cargo build --offline
cargo build --offline --bin mihray-cli
```

二进制输出位于 `target/debug/mihray`（GUI）和 `target/debug/mihray-cli`。

## 运行 GUI

```bash
./target/debug/mihray /path/to/project.json
```

第一个位置参数是工程路径（默认 `./project.json`）。如果文件不存在，GUI 会创建一个默认的 v2 工程。可用 `MIHRAY_FONT=/path/to/font.ttf` 覆盖中文字体。

## 使用 CLI

`mihray-cli` 直接读写工程文件，因此可以和 GUI 同时运行（GUI 会热重载）。可以先从 `--help` 或 `schema` 开始。

```bash
CLI=./target/debug/mihray-cli
DEMO=/tmp/mihray-demo
mkdir -p "$DEMO"

# 从零构建一个单通道工程。
$CLI -p "$DEMO" channel add --name Piano --program 0 --volume 0.8
$CLI -p "$DEMO" pattern add --name Verse
$CLI -p "$DEMO" track add --name Lane --linked-channel Piano
$CLI -p "$DEMO" clip add --track Lane --pattern Verse --start 0

# 音符以节拍为单位；长度和起点都是数字。
$CLI -p "$DEMO" notes set --pattern Verse --channel Piano \
  --notes '[{"key":60,"velocity":96,"start":0,"length":1},
            {"key":64,"velocity":96,"start":1,"length":1},
            {"key":67,"velocity":96,"start":2,"length":2}]'

$CLI -p "$DEMO" info
$CLI -p "$DEMO" export --output "$DEMO/mix.wav"
```

常用命令：`info`、`schema`、`channel add/set/delete`、
`pattern add/set/delete`、`track add/set/delete`、`clip add/set/delete`、
`notes get/set/add/transpose/clear`、`project set`、`export`，以及
`score check/apply/render`。每条命令都会打印一个紧凑的 JSON 对象；
失败时会打印带稳定 `code` 的 JSON 错误（`USAGE`、`NOT_FOUND`、
`VALIDATION`、`IO`、`LOCK_BUSY`、`CONFLICT`）。

### ScoreScript 示例

```bash
$CLI -p "$DEMO" score check  --input scores/examples/lydian_piano.v2.txt
$CLI -p "$DEMO" score apply  --pattern Verse --channel Piano \
  --input scores/examples/lydian_piano.v2.txt
$CLI score render --input scores/examples/lydian_piano.v2.txt --output out.mid
```

语言说明见 [`docs/score.md`](docs/score.md)，示例乐谱见
[`scores/examples/`](scores/examples)。

## 工程格式

一个工程就是一个 `project.json`（仅支持 v2）加上若干图案 `.mid` 文件：

```json
{
  "version": 2,
  "soundfont": "/usr/share/soundfonts/FluidR3_GM.sf2",
  "loop_playback": false,
  "bpm": 120.0,
  "key": "C",
  "channels": [
    { "id": 0, "name": "Piano", "midi_channel": 0, "program": 0,
      "volume": 0.8, "pan": 0.0, "muted": false, "solo": false,
      "articulation": "sustain" }
  ],
  "patterns": [
    { "id": 0, "name": "Verse", "file": "midi/pattern01.mid" }
  ],
  "tracks": [
    { "id": 0, "name": "Lane", "muted": false, "solo": false,
      "linked_channel": 0,
      "clips": [ { "pattern": 0, "start": 0.0, "length": null,
                   "offset": 0.0, "muted": false } ] }
  ]
}
```

`Project.bpm` 是播放、导出、钢琴卷帘和时间线几何的唯一速度权威。片段和音符的 `start`/`length`/`offset` 以**节拍**为单位；`export --start/--end` 和 `info.duration` 以**秒**为单位。

## 仓库结构

| 路径 | 用途 |
|---|---|
| `src/main.rs`, `src/ui/` | GUI 外壳、监听器、传输控制、播放列表、混音器、钢琴卷帘、对话框 |
| `src/arrangement.rs` | 纯片段窗口、可听性和播放调度逻辑 |
| `src/project.rs` | `project.json` 模型、加载/保存、加锁、规范化 |
| `src/midi.rs` | MIDI 解析/写入与节拍转换 |
| `src/engine.rs` | 实时 FluidSynth 播放 |
| `src/render/` | 离线 WAV/MP3 渲染 |
| `src/score/` | 纯 Rust 的 ScoreScript v2 解析器、编译器和应用器 |
| `src/bin/mihray-cli/` | CLI |
| `tests/` | CLI 集成测试与测试夹具 |
| `scripts/qa/` | 私有嵌套 KWin 的 GUI QA 测试框架 |
| `AGENTS.md` | 详细的 CLI 语法、工程格式和 GUI 不变量 |

## 测试

```bash
cargo test --offline
```

库和 CLI 由单元测试与集成测试覆盖。`scripts/qa/` 下的 GUI QA 测试框架运行在私有嵌套 KWin/XWayland 会话中，属于可选项。不要在无头 CI 中直接运行 GUI。

## 项目状态

早期阶段（v0.1.0），深受 [`AGENTS.md`](AGENTS.md) 中描述的智能体驱动作曲工作流以及 `mihray-compose` 技能影响。工程模型已足够稳定，可用于脚本；GUI 是一个可用但仍在演进的 FL 风格编排外壳。

## 许可证

本项目以 [MIT 许可证](LICENSE) 开源发布。

Copyright (c) 2026 goddonebianu
