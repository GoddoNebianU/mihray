# mihray GUI 重构设计

状态：已落地（`src/ui/theme.rs` + `src/ui/widgets/`）。
目标：把现有 egui 界面从“每个文件各自决定颜色和间距”的统一化不足状态，收敛成一套
桌面 DAW 的视觉与控件体系；行为、快捷键、持久化格式、撤销语义、文件监听全部不变。

## 1. 全界面审计

审计口径：每个界面看四件事——层级（谁压谁）、密度（一屏信息量）、控件一致性
（同一种控件是否只有一种画法）、状态可见性（选中/悬停/按下/禁用/焦点）。

### 1.1 菜单栏 `src/ui/menubar.rs`
- 现状：`ui.menu_button` 默认样式，File/Edit/View/Channel/Pattern/Track 六组平铺；
  禁用态只靠变暗，没有快捷键提示。
- 问题：菜单弹层使用默认深灰卡片，和主界面背景没有层级差；Undo/Redo 等已经有真实
  快捷键的项没有任何提示。
- 改法：菜单弹层走主题的 `window_fill`/`window_stroke`；Undo/Redo、Select All、Delete
  用 `Button::shortcut_text` 标出真实快捷键；分组之间用分隔线。

### 1.2 传输条 `src/ui/shell.rs`
- 现状：Play/Stop 按钮、位置滑杆、`0.00 / 5.50s | 48000Hz` 文本、Loop、BPM 全部挤在
  一行，没有主次。
- 问题：位置滑杆和读数混在一起；BPM 的 DragValue 没有标签层级；禁用态不可辨。
- 改法：左侧播放控制（固定尺寸按钮），中间位置滑杆 + 等宽读数（下沉表面），右侧
  Loop 与 BPM（BPM 放进带边框的 “TEMPO” 段）。所有数值用 11px 等宽。

### 1.3 视图标签 `src/ui/shell.rs`
- 现状：`selectable_label` 两个 + 钢琴卷帘只读标签。
- 问题：选中态依赖默认的蓝色矩形，和其他选中语义不一致；高度不统一。
- 改法：共享 `widgets::tab`：26px 高、选中态用 raised 表面 + 底部 2px 强调线，
  非选中只有文字；钢琴卷帘标签用只读 `badge`。

### 1.4 左侧 Browser（Channel Rack + Pattern Picker）`src/ui/browser.rs`
- 现状：每个通道一个 `Frame::group`，内部 `heading` + 选择标签 + Ch 号 + 齿轮；
  滑杆使用 `Slider::text("Vol")`，数值框、轨道、文字三段互相挤；Mute/Solo 和发音法
  ComboBox 在同一行强行塞下。
- 问题：`Channels`/`Patterns` 用 16px heading，和整个桌面 DAW 的密度不匹配；
  滑杆数值和标签错位；通道内容重复实现（mixer 又写一遍）；没有空状态；Pattern
  帮助文案是一整段小字，长期使用会变成噪音。
- 改法：共享 `channel_strip` 控件（browser 与 mixer 同一套）；面板标题用
  `widgets::panel_header`（12px 标题 + 右侧操作 + 底部细线）；电平行用
  `level_slider`（固定标签宽 + 轨道 + 右对齐数值）；Mute/Solo 用语义色 chip；
  发音法统一 ComboBox 宽度；通道/Pattern 为空时显示 `empty_state`；帮助文案降为
  单行 muted hint。

### 1.5 Playlist `src/ui/playlist*.rs`
- 现状：`playlist_paint.rs` 自带一套常量色（BG/RULER/GUTTER/GRID/PLAYHEAD），
  `playlist_scroll.rs` 又自带滚动条颜色；工具栏是裸 `ui.horizontal`。
- 问题：三处深灰互不相同，且和主题无关；clip 选中只靠白色描边；轨道头 M/S 是手绘
  方块，和真实控件状态不一致；ruler/gutter 没有面板层级。
- 改法：只换视觉，不动几何：颜色全部来自 `theme::color`；工具栏改为
  `panel_header` + 图标/文本按钮；clip 选中用强调色 2px 描边，未选中用 clip 色
  半透明描边；轨道头 M/S 保留手绘命中区域但颜色走 token；空轨道区显示弱化提示。
  **裁剪、滚动、缩放、命中测试、拖拽/裁剪语义一律不动。**

### 1.6 Mixer `src/ui/mixer.rs`
- 现状：和 browser 几乎逐行重复的通道控件，`Frame::group` 卡片宽度 170，底部一段
  错误文案（`混音器==只调整通道` 有拼写错误）。
- 问题：重复实现导致两边样式漂移；通道条没有“推子”感；空状态是居中一句话。
- 改法：复用 `channel_strip` 的 Mixer 布局（固定 156px 条、标题 + Ch badge、
  程序/电平/声像/状态/发音法/属性按钮）；每个通道条用 surface card；空状态用
  `empty_state`；底部说明改为单行 hint 并修正文案。

### 1.7 Piano Roll `src/editor.rs`
- 现状：文件顶部自带 20 多个颜色常量（PANEL_BG/GRID_BG/ROW_*/RULER_*/WHITE_KEY…），
  工具栏两行裸控件，`if !ui.visuals().dark_mode` 强行覆盖 Visuals。
- 问题：和主题完全脱节；工具按钮没有“当前工具”的强指示；数值条（BPM/PPQ/音符数）
  是普通 label；颜色常量修改要跨文件同步。
- 改法：颜色常量改为引用 `theme::color` 与 `theme::note::PALETTE`；移除强制
  Visuals 覆盖；工具栏第一行用标题 + badge + 按钮，第二行工具用 tab 式选中标签；
  保留所有控件、ID、快捷键、命中测试与几何常量。

### 1.8 Dialogs `src/ui/dialogs.rs`、`src/ui/props.rs`
- 现状：Modal 使用默认 `Frame::popup`；标题 `heading`；按钮裸排；错误用硬编码红色；
  属性窗口用默认 egui Window（标题栏样式和主界面不一致）。
- 问题：确认删除的危险按钮只是填了暗红，和普通按钮高度/边距不同；错误文本没有图标
  或背景，容易被忽略；表单行距每一处自己写。
- 改法：统一 `theme::frame_modal()`；标题 `dialog_title` + 一行 hint；表单用
  `widgets::form_grid`；底部 `dialog_footer`（主按钮/危险按钮 + 取消）；错误用
  `widgets::error_banner`；属性窗口套同一 modal frame。**transient state 规则不变：
  每个 `Dialog` 在 `Open` 时原样 re-store，只有 Cancel/Confirm 清空。**

### 1.9 Welcome `src/ui/shell.rs`
- 现状：垂直居中，`heading("mihray")` + “未打开工程” + 两枚默认按钮。
- 问题：空白画布，没有任何引导；按钮宽度不一致。
- 改法：居中卡片（surface + border），标题 16px、副标题 muted、两枚 180px 主/次按钮，
  底部一行关于快捷键/文件的 hint。仍是同一个 `welcome` 入口。

### 1.10 Status bar `src/ui/mod.rs`
- 现状：一行 path + 分隔符 + 导出状态 + 红色错误；颜色硬编码。
- 问题：错误和导出状态没有语义色区分；长路径没有裁剪策略。
- 改法：左侧 path（muted，`truncate` 到可用宽度），右侧语义状态 chip
  （success/error/neutral）；错误前加 `⚠`，颜色走 token，不靠颜色单独传达。

### 1.11 右键菜单 / tooltip / 错误与空状态
- 右键菜单：沿用 egui popup，主题统一圆角/边框/阴影；文案不变。
- Tooltip：12px，`tooltip_width` 统一；图标按钮一律带 hover text。
- 错误：状态栏与 modal 内统一 `error_banner`（图标 + 文本 + error 色）。
- 空状态：Browser 两段、Mixer、Piano Roll 过小窗口、Welcome 统一 `empty_state`。

## 2. Token 表

### 2.1 颜色（`theme::color`）

| Token | 值 | 用途 |
|---|---|---|
| `BG` | `#121317` | 应用/中央画布最底层 |
| `PANEL` | `#17181d` | 顶栏/底栏/左栏面板 |
| `SURFACE` | `#1e2027` | raised：卡片、菜单、通道条 |
| `SURFACE_HOVER` | `#262933` | raised 悬停 |
| `SUNKEN` | `#101115` | 下沉：输入框、滑杆槽、LCD |
| `BORDER` | `#2b2e38` | 细边框/分隔 |
| `BORDER_STRONG` | `#3a3e4b` | 悬停/聚焦边框 |
| `TEXT` | `#e6e8ee` | 主文本（15.1:1） |
| `TEXT_SECONDARY` | `#9aa1b0` | 次文本（7.2:1） |
| `TEXT_MUTED` | `#858c9b` | 提示/占位（4.8:1 on surface） |
| `ACCENT` | `#6ea8ff` | 唯一主强调色（7.0:1） |
| `ACCENT_DIM` | `#2f4f86` | 选中填充/焦点 |
| `SUCCESS` | `#4fb477` | 导出成功/独奏 on |
| `WARNING` | `#d9a441` | 警告 |
| `ERROR` | `#e5645f` | 错误/删除危险（5.1:1） |
| `DANGER_BG` | `#5a2a2c` | 危险按钮底色 |
| `PLAYHEAD` | `#ff8a6b` | 播放头 |
| `MUTE` | `#d46a6a` | 静音 on |
| `SOLO` | `#4fb477` | 独奏 on |

对比度全部用 WCAG 计算过：小字 ≥ 4.5:1；颜色从不作为唯一状态指示（M/S 有字母，
错误有 `⚠`，选中同时有边框/底纹）。

### 2.2 间距（4px 网格）
`XS 4` · `SM 8` · `MD 12` · `LG 16` · `XL 24` · `XXL 32`。

### 2.3 圆角
`SM 3`（chip/badge）· `MD 4`（按钮/输入/卡片）· `LG 6`（modal/窗口）。

### 2.4 字号层级
`Small 11` · `Body 12` · `Button 12` · `Heading 14` · `Title 16`。
等宽读数（位置/时长/BPM/PPQ）用 `Monospace 11`。

### 2.5 控件高度
`COMPACT 24`（图标按钮、chip）· `DEFAULT 28`（按钮、输入、ComboBox、滑杆行）·
`LARGE 32`（dialog 主按钮、welcome 按钮）。

### 2.6 边框与层级
- 面板：`PANEL` 填充 + 1px `BORDER`。
- raised：`SURFACE` + 1px `BORDER`，圆角 4。
- sunken：`SUNKEN` + 1px `BORDER`。
- modal/窗口：`SURFACE` + 1px `BORDER_STRONG` + 8px 阴影。
- 滑块轨道 4px，handle 圆点 12px；滚动条 10px，thumb `BORDER_STRONG`。

## 3. 组件清单（重复实现 → 共享 widget）

| 组件 | 原实现位置 | 新位置 |
|---|---|---|
| 通道控件（程序/电平/声像/M-S/发音法） | `browser.rs` + `mixer.rs`（逐行重复） | `widgets::channel::channel_strip` |
| 面板标题 + 右侧操作 | browser 两处、playlist 工具栏、mixer 说明 | `widgets::panel::panel_header` |
| section/card 容器 | `Frame::group` 各处 | `widgets::panel::card_frame` |
| 图标按钮 | `small_button("+")`, `"−"`, `"⚙"` | `widgets::controls::icon_button` |
| 视图/工具标签 | `selectable_label` 多处 | `widgets::controls::tab` |
| 电平滑杆行 | browser + mixer + props | `widgets::controls::level_slider` |
| Mute/Solo chip | browser/mixer `checkbox` | `widgets::controls::status_chip` |
| 表单 Grid | dialogs + props + note props | `widgets::form_grid` |
| Dialog 标题 / 底部按钮 | dialogs 三处 + props 四处 | `widgets::dialog_title`, `dialog_footer` |
| 错误文本 | 硬编码红色 5 处 | `widgets::error_banner` |
| 空状态 | mixer 一句、welcome 裸排 | `widgets::empty_state` |
| 状态色分类 | status_bar 内联 if | `widgets::feedback::export_tone`（纯函数） |

## 4. 每个界面的改法与前后对比要点

| 界面 | 前 | 后 |
|---|---|---|
| 菜单 | 默认弹层、无快捷键提示 | 主题弹层、真实快捷键、分组分隔 |
| 传输 | 全部一行、读数混排 | 播放控制 / LCD 读数 / Loop+Tempo 三段 |
| 标签 | 默认选中矩形 | 26px tab + 底部强调线 |
| Browser | 16px heading、滑杆错位、无空状态 | 面板标题、共享通道条、语义 chip、空状态 |
| Playlist | 三套私有深灰、白描边选中 | token 色、clip 色描边、强调色选中、轨道头一致 |
| Mixer | 重复实现、固定卡片、错字 | 共享通道条、surface card、空状态、修正文案 |
| Piano Roll | 20+ 文件私有颜色、强覆盖 Visuals | theme 色板、tab 工具、标题+badge、无覆盖 |
| Dialogs | 默认 popup、裸按钮、硬编码红字 | 统一 modal 壳、表单网格、主/危险/次按钮、错误条 |
| Welcome | 空白居中两按钮 | 居中卡片 + 主/次按钮 + hint |
| Status | 硬编码红/灰 | 语义 chip + 长路径裁剪 + `⚠` |
| Tooltip/右键 | 默认 | 统一 12px、圆角/边框/阴影 |

## 5. 分阶段计划与回归风险

1. **Token 与主题**（`theme.rs`）：先只加 `apply_theme`，不改界面；用基准截图确认
   全局控件外观稳定。
2. **共享控件**（`widgets/`）：新控件先与旧控件并存，逐个替换 browser/mixer。
3. **外壳**：menubar/transport/tabs/status/welcome。
4. **Playlist 视觉**：只改 `playlist_paint`/`playlist_scroll` 的颜色与工具栏，几何文件
   （`playlist_geometry`/`playlist_nav`/`playlist_model`）不动。
5. **Dialogs/props**：统一 modal 壳与表单；保持 re-store 规则。
6. **Piano Roll**：颜色/工具栏；不动手势、命中测试、撤销。
7. **QA**：原有 9 个场景全部重跑；新增 `redesign-v2` 覆盖全界面与状态。

回归风险：
- **布局位移** → QA 脚本是像素坐标，主题 padding 会让坐标漂移。缓解：外壳高度保持
  22/28/22，左栏 340，中央 margin 8；跑完按截图校准脚本。
- **选中态语义** → `selectable_label` 依赖 `visuals.selection`；主题改这个会影响
  文本选中。缓解：selection 仅用于文本/选中背景，tab 用自定义绘制。
- **焦点可见性** → egui 把 focus 归入 active 视觉；主题给 active 加 1.5px 强调边框。
- **Playlist 命中** → 不改 rect 计算，只改填充色；用 `playlist-scroll`/`clip-length`
  的像素断言防回归。
- **Modal transient state** → 只改壳函数，不改 `Dialog` 分支的 take/re-store。
- **性能** → 主题只在启动时 `apply`；paint 路径不新增分配（颜色都是 const，控件
  复用现有 `Ui`）。

## 6. 明确不改的东西

- 行为：菜单项、快捷键、双击重命名、右键菜单、拖拽/裁剪、命中测试、焦点行为、
  modal 再存储、held input note-off。
- 数据：`project.json` v2、`.mid` 文件、BPM/拍语义、undo/redo 序列与容量。
- 基础设施：watcher 的 100ms 轮询、CLI、导出、XFd 文件选择器、`.mihray.lock`。
- 不新增 Web 前端、不换 UI 框架、不加依赖、不引入图片资源。
- 不提交 git。
