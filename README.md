# mihray

[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/Rust-2021-000000?logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![egui](https://img.shields.io/badge/egui-0.35-1F6FEB)](https://github.com/emilk/egui)
[![FluidSynth](https://img.shields.io/badge/FluidSynth-audio-6A5ACD)](https://www.fluidsynth.org/)

mihray 是一个 FL Studio 风格的编曲软件，用 Rust 写的。它有一个桌面界面（egui），外加一个给脚本和 AI 用的命令行工具。

界面负责播放和编辑；命令行工具直接读写工程文件。两者可以同时开着——命令行一改，界面会在 100 毫秒内自动刷新。命令行不碰声卡，但能把整段音乐离线导出成 WAV 或 MP3。

界面目前只有中文。

![播放列表：左侧通道机架和图案库，右侧两条泳道上的片段与播放头](screenshots/playlist.png)

| 混音器 | 钢琴卷帘 |
| --- | --- |
| ![混音器：每个通道一条通道条，可调音量、声像、静音、独奏和奏法](screenshots/mixer.png) | ![钢琴卷帘：音符按 MIDI 通道着色，下方是力度条](screenshots/piano-roll.png) |

![工程设置对话框：调号下拉框和 SoundFont 路径](screenshots/dialogs.png)

## 先把程序跑起来

需要 Rust、FluidSynth 开发库和一个 SoundFont。Debian/Ubuntu 上：

```bash
sudo apt install libfluidsynth-dev fluid-soundfont-gm
cargo build --offline
./target/debug/mihray
```

`mihray` 后面可以跟工程文件路径，不给就用当前目录的 `project.json`；文件不存在时会新建一个。中文显示不对时可以用 `MIHRAY_FONT=/path/to/font.ttf` 指定字体。

只要命令行工具的话：`cargo build --offline --bin mihray-cli`，生成 `target/debug/mihray-cli`。

## 一个工程长什么样

工程就是一个 `project.json` 加若干个 `.mid` 图案文件。四个东西需要认识：

- **通道**：一件乐器，最多 16 个，每个占一个 MIDI 通道。
- **图案**：一个多通道的 `.mid` 文件。同一个图案可以被多个片段反复使用。
- **轨道**：播放列表里的一条泳道。
- **片段**：把一个图案放到泳道上某段位置。

音符的起止时间都按**节拍**算，速度只看 `project.json` 里的 `bpm`。图案 `.mid` 文件自带的速度只当备注，播放时不理它。

## 用命令行写曲子

命令行直接改文件，所以可以边开界面边写。下面从零建一个单通道工程：

```bash
CLI=./target/debug/mihray-cli
DEMO=/tmp/mihray-demo
mkdir -p "$DEMO"

$CLI -p "$DEMO" channel add --name Piano --program 0
$CLI -p "$DEMO" pattern add --name Verse
$CLI -p "$DEMO" track add --name Lane --linked-channel Piano
$CLI -p "$DEMO" clip add --track Lane --pattern Verse --start 0
$CLI -p "$DEMO" notes set --pattern Verse --channel Piano \
  --notes '[{"key":60,"velocity":96,"start":0,"length":1},
            {"key":64,"velocity":96,"start":1,"length":1},
            {"key":67,"velocity":96,"start":2,"length":2}]'

$CLI -p "$DEMO" info
$CLI -p "$DEMO" export --output "$DEMO/mix.wav"
```

`--help` 看单个命令的用法，`schema` 给出机器可读的完整语法。命令成功时往标准输出打印一行 JSON，出错时往标准错误打印一行带 `code` 的 JSON，用退出码区分错误类型。

导出 MP3 需要装了 `libmp3lame` 的 `ffmpeg`；WAV 不需要额外工具。

## 文本记谱

mihray 还支持一种叫 ScoreScript 的文本记谱格式，可以检查、塞进图案的某个通道，或者单独渲染成 MIDI：

```bash
$CLI -p "$DEMO" score check  --input scores/examples/lydian_piano.v2.txt
$CLI -p "$DEMO" score apply  --pattern Verse --channel Piano \
  --input scores/examples/lydian_piano.v2.txt
$CLI score render --input scores/examples/lydian_piano.v2.txt --output out.mid
```

语法见 [docs/score.md](docs/score.md)，例子在 [scores/examples/](scores/examples)。

## 其他

`project.json` 的全部字段、CLI 命令细节、快捷键、界面操作和已知坑都写在 [AGENTS.md](AGENTS.md)，那里是比本文件更全的参考。

测试和 GUI QA：

```bash
cargo test --offline
```

`scripts/qa/` 下的 GUI 测试跑在独立的嵌套 KWin 会话里，可选；别在无头环境里直接开 GUI。

## 许可证

MIT，见 [LICENSE](LICENSE)。
