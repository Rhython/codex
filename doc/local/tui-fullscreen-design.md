# TUI 全屏交互设计

## 1. 文档目的

本文定义 Codex TUI 全屏会话界面的完整目标架构，包括：

- inline 与 fullscreen 两种渲染模式。
- 固定底部输入区和可滚动会话历史。
- alternate screen、终端恢复和原生 scrollback 协调。
- 键盘与鼠标的统一输入模型。
- Statusline 下方的树状 subagent 列表、折叠、延迟清理及鼠标点击切换。
- overlay、popup、文本选择、链接和 composer 的鼠标行为。
- 状态一致性、错误处理、性能、安全和测试要求。

本文是独立设计规范，不依赖开发历史或提交记录。实现状态单独记录在 `doc/local/tui-fullscreen-implementation-status.md`。

`tui-fullscreen-ux-improvements-design.md` 是本文的增量规范。关于 agent UI，它明确替代本文中单行 agent strip 的布局、候选集、溢出和生命周期描述；实现应采用 statusline 下方的可折叠 agent tree。

## 2. 背景

Inline TUI 将完成的历史内容写入终端原生 scrollback，并在终端底部维护动态 viewport 来显示 active cell、composer 和状态行。它保留了终端原生选择与回滚体验，但应用难以稳定控制以下行为：

- composer 始终固定在屏幕底部。
- 会话历史按页滚动和精确跳转。
- 用户离开底部后的新内容提示与自动跟随。
- 鼠标命中、点击、拖动和区域化滚动。
- 多个 subagent 的持续状态展示与快速切换。
- resize、流式输出、overlay 与 scrollback 之间的单一所有权。

Fullscreen TUI 使用 alternate screen，由应用拥有完整屏幕、viewport 和鼠标输入。它以固定 bottom surface 为交互中心，上方 transcript 独立滚动，并在 bottom surface 中持续展示正在工作的 subagent。

Fullscreen 的渲染优化分为三个相互独立的层次：只为可见 transcript 构造展示行、为当前终端尺寸构造确定性的完整逻辑帧、比较前后帧并只向终端提交变化 cell。这里的“增量渲染”默认指最后一层；不得为了减少 widget 调用而牺牲完整帧和终端状态一致性。

## 3. 设计原则

### 3.1 单一语义数据源

Inline 与 fullscreen 共享 transcript cell、active cell、thread metadata 和 bottom pane 数据。渲染模式只改变屏幕组合与终端写入策略，不复制会话状态，不重写模型上下文。

### 3.2 键盘能力与鼠标能力等价

任何鼠标可触发的核心操作都必须存在键盘等价路径。鼠标提供直接操作，不成为访问 thread、popup 或 transcript 功能的唯一方式。

### 3.3 渲染产生命中信息

只有渲染器知道文本经过换行、截断和响应式布局后的真实坐标。可点击区域必须由已完成帧生成，事件处理不得用字符串长度重复推算布局。

### 3.4 Modal 优先

屏幕最上层交互面拥有输入。Modal、overlay 和 popup 出现时，背后的 transcript、agent strip 和 composer 不响应点击或滚轮。

### 3.5 终端状态可恢复

Alternate screen、mouse capture、光标样式、raw mode 和事件流必须有明确 owner，并在正常退出、panic、外部程序和初始化失败路径中恢复。

### 3.6 稳定身份与顺序

Subagent 展示和点击目标使用 `ThreadId`，不使用可变化的昵称或显示下标。列表遵循 first-seen spawn order，状态刷新不得导致无意义重排。

### 3.7 完整逻辑帧与增量提交

每次 draw 必须得到当前尺寸下完整且确定的逻辑帧，包括默认空白、样式、链接、光标和 hit map。终端提交层比较上一成功帧与下一帧，只发送变化 cell。局部脏区域只能作为构帧优化，不能成为屏幕正确性的唯一来源。

### 3.8 明确降级优于隐式失效

Terminal capability、screen reader、mouse reporting 或增量提交不可靠时，应用选择可解释的 inline、keyboard-only、scroll-only mouse 或 full repaint 路径。降级原因可查询，且不得静默留下不可用的点击、选择或损坏画面。

## 4. 范围

### 4.1 包含

- `[tui].render_mode` 配置与 `/tui` 命令。
- 全屏 transcript、fixed bottom surface 和自动跟随。
- Transcript 审阅、搜索、跳转、导出和临时写回 native scrollback。
- 键盘翻页、跳转、鼠标滚轮和滚动条拖动。
- 每帧 mouse hit map 与分层事件路由。
- Statusline 下方 agent tree、树状折叠、Finished retention、空树隐藏和点击切换。
- Popup/list 行点击、composer 光标定位和文本选择。
- Fullscreen tool/activity output block 折叠；详细语义见 [`tui-fullscreen-output-folding-design.md`](tui-fullscreen-output-folding-design.md)。
- Sticky prompt、常驻 jump-to-bottom、expanded block surface、turn-divider 默认密度与 agent tree；详细语义见 [`tui-fullscreen-ux-improvements-design.md`](tui-fullscreen-ux-improvements-design.md)。
- Transcript 文本选择、复制、链接激活和新内容提示点击。
- Overlay 与主全屏界面的 alternate-screen 嵌套。
- 从 fullscreen 返回 inline 时重建终端 scrollback。
- 完整逻辑帧、增量 cell 提交、full repaint 回退和提交失败恢复。
- Mouse、screen reader、multiplexer 和终端能力降级。
- 跨平台行为、测试和性能约束。

### 4.2 不包含

- 改变服务端 thread、turn 或 agent API。
- 改变 rollout 持久化格式。
- 将 UI 状态注入模型可见上下文。
- 依赖终端私有鼠标协议或特定终端扩展。
- 自动打开任意不受信任 URL。
- 鼠标悬停触发具有副作用的操作。
- 将 fullscreen 设为无条件默认值。

## 5. 术语

| 术语 | 定义 |
| --- | --- |
| transcript | 已完成 history cells 与正在输出的 active cell 组成的会话历史。 |
| viewport | transcript 在屏幕中可见的矩形区域。 |
| bottom surface | agent strip、composer、active bottom view、状态行和提示区组成的固定底部区域。 |
| agent strip | bottom surface 内用于展示 Main 与相关 subagent 的一行导航条。 |
| displayed thread | transcript 正在展示的 thread；切换期间以用户实际看到的内容为准。 |
| follow bottom | viewport 自动对齐 transcript 尾部的状态。 |
| pinned viewport | 用户离开底部后，viewport 固定在某个历史位置的状态。 |
| hit region | 一帧中与一个鼠标动作绑定的终端坐标矩形。 |
| interaction layer | 决定鼠标事件优先级的 UI 层。 |
| logical frame | 当前终端尺寸下完整的 cell buffer、光标和 hit map，不等同于已经写入终端的内容。 |
| presented frame | 已成功提交到 terminal backend、可作为下一次 diff 基准的 logical frame。 |
| damage | 语义或布局变化影响的 surface/rect 集合，只用于优化构帧。 |
| full repaint | 不信任前一屏幕状态时，显式重写整个 viewport 的提交策略。 |

## 6. 用户入口

### 6.1 配置

```toml
[tui]
render_mode = "fullscreen"
mouse_mode = "full"
fullscreen_repaint = "auto"
auto_scroll = true
copy_on_select = false
scroll_speed = 3.0
scroll_acceleration = true
fullscreen_output_blocks = "auto"
```

| 值 | 行为 |
| --- | --- |
| `inline` | 默认值。完成的会话历史进入终端原生 scrollback。 |
| `fullscreen` | 主会话在 alternate screen 内由应用全屏渲染。 |

Fullscreen 依赖 alternate screen。`--no-alt-screen` 或 `tui.alternate_screen = "never"` 对 fullscreen 具有否决权；发生冲突时使用 inline 并显示原因。

补充配置语义：

| 配置 | 值 | 行为 |
| --- | --- | --- |
| `mouse_mode` | `full` | 捕获滚轮、点击、拖动和 hover。 |
| `mouse_mode` | `scroll` | 捕获鼠标事件，但只消费滚轮；点击、拖动和 hover 无应用内副作用。 |
| `mouse_mode` | `off` | 不开启 mouse capture，选择和点击完全交还终端。 |
| `fullscreen_repaint` | `auto` | 默认增量提交；在不可信终端或状态失效后使用一次或持续 full repaint。 |
| `fullscreen_repaint` | `incremental` | 强制增量 cell 提交，主要用于诊断。 |
| `fullscreen_repaint` | `full` | 每帧重写整个 viewport，作为兼容性回退。 |
| `auto_scroll` | `true` / `false` | 控制新内容是否自动跟随；需要用户响应的 modal 不受该设置阻止。 |
| `copy_on_select` | `true` / `false` | 控制 transcript selection 是否在 mouse release 后自动复制。 |
| `scroll_speed` | `0.25..=20.0` | Wheel event 的基础行倍率；终端 profile 可以提供默认值，显式配置优先。 |
| `scroll_acceleration` | `true` / `false` | 是否在短时间内连续滚动时提高位移；最终值仍受单帧上限约束。 |
| `fullscreen_output_blocks` | `auto` / `collapsed` / `expanded` | Fullscreen normal view 的 output block 初始 global mode；详细规则见专项折叠设计。 |

`mouse_mode = "off"` 时 mouse hit map 可以继续生成用于快照和诊断，但不得开启 capture 或分发 mouse action。高优先级配置覆盖、CLI override、screen reader 和 capability fallback 的最终决策统一产出 `EffectiveTuiCapabilities`，供 `/tui` 查询，不允许各模块分别猜测。

### 6.2 Slash command

| 命令 | 行为 |
| --- | --- |
| `/tui` | 显示有效渲染模式和切换说明。 |
| `/tui fullscreen` | 持久化并切换到 fullscreen。 |
| `/tui inline` | 持久化并切换到 inline。 |

Slash command 列表将用法显示为 `/tui [inline|fullscreen]`。参数候选 popup 在输入 `/tui ` 后提供 `inline` 和 `fullscreen`，支持方向键、Tab、Enter 和鼠标选择。

### 6.3 键盘导航

| 输入 | 行为 |
| --- | --- |
| `PageUp` / `PageDown` | Transcript 上下翻页。 |
| `Ctrl+Home` / `Ctrl+End` | 跳到 transcript 顶部或底部。 |
| `Alt+Left` / `Alt+Right` | 按 spawn order 切换 agent thread。 |
| `/subagents` | 打开完整 agent picker。 |

这些键只是默认 binding。Fullscreen 使用现有 keymap action，不在事件处理器中硬编码按键：

| Action | 默认输入 | 行为 |
| --- | --- | --- |
| `transcript.scroll_line_up/down` | `Up` / `Down`，仅 transcript review | 滚动一行。 |
| `transcript.scroll_half_page_up/down` | `PageUp` / `PageDown` | 滚动半个 viewport。 |
| `transcript.scroll_page_up/down` | 可配置 | 滚动一个 viewport 减一行。 |
| `transcript.scroll_top/bottom` | `Ctrl+Home` / `Ctrl+End` | 跳到顶部或底部；bottom 恢复 follow。 |
| `transcript.previous/next_prompt` | review mode 中 `{` / `}` | 按 user prompt 跳转。 |
| `transcript.search` | review mode 中 `/` | 打开 transcript 搜索。 |
| `transcript.next/previous_match` | review mode 中 `n` / `N` | 跳到搜索匹配。 |

Footer、新内容按钮和帮助文本从 effective keymap 获取提示。无法产生 `Ctrl+End` 的终端或键盘不得显示不可用提示。

### 6.4 Transcript review

Fullscreen 继续复用现有 transcript overlay 作为审阅模式，不创建另一份 transcript 数据：

- 使用现有可配置的 open-transcript action 进入，Esc 或 close-transcript action 返回 composer。
- `/` 打开搜索；Enter 接受查询；Esc 恢复搜索前 scroll anchor；`n` / `N` 在关闭搜索框后仍可跳转。
- 支持逐行、半页、整页、顶部/底部和前后 user prompt 导航。
- `[` 将当前 displayed thread 的完整 transcript 临时写入 native scrollback，所有可展开 tool output 使用完整展示；退出 review 后恢复 fullscreen，下一次重新生成。
- `v` 将同一文本投影写入临时文件并交给 `$VISUAL` 或 `$EDITOR`；复用外部程序的 terminal restore 流程。
- 搜索索引基于语义 cell 文本，不基于 wrapped rows；resize 不改变 match identity。
- Streaming tail 可搜索但用 revision 标识；内容修订导致当前 match 失效时跳到下一有效 match 并显示非阻塞说明。
- 默认只审阅当前 displayed thread。跨 thread 搜索不在首期范围内，避免结果与输入权限混淆。

## 7. 屏幕组成

### 7.1 宽屏布局

```text
┌──────────────────────────────────────────────────────────────────┐
│ transcript                                                       │
│                                                                  │
│ active response / command output                                 │
│                                                                  │
│ ↓ 3 new items · click or <bottom binding> to follow              │
├──────────────────────────────────────────────────────────────────┤
│ Agents  [● Main]  ◉ explorer  ◌ tests  ! reviewer  +2            │
│ › composer                                                       │
│ gpt-5.6 · high · project/path                       Context 42%   │
└──────────────────────────────────────────────────────────────────┘
```

从上到下依次为 transcript viewport、新内容提示或滚动条、agent strip、composer/active bottom view 和 footer。Agent strip、composer 和 footer 共同属于 fixed bottom surface；transcript 使用剩余高度。

### 7.2 窄屏布局

Agent strip 按以下顺序压缩：

1. 去掉 role，仅保留 nickname 或 agent path 的末段。
2. 将状态文字缩为单字符符号。
3. 保留 Main、displayed thread、需要用户处理的 thread 和尽可能多的 running thread。
4. 其余项目折叠为 `+N`。
5. 极窄时显示 `Agents N · <displayed>`，点击打开完整 picker。

响应式压缩不能截断 grapheme cluster。宽度计算使用终端显示宽度，而不是字节数。

### 7.3 Modal 与 popup

Approval、request-user-input、picker 或其他 modal bottom view 激活时，agent tree 可以隐藏以保证主要交互空间。已隐藏 tree 不注册 hit region。Composer popup 向上扩展，只改变 bottom surface 高度，不改变 transcript 数据。

## 8. Agent strip 设计

> **已被增量设计替代。** 本节保留为首期单行 strip 的历史背景，不再是实现目标。Statusline 下方 agent tree、每行一个代理、fold、Finished 30 秒 retention、selected timer reset，以及只剩 Main 时整块隐藏的权威语义见 [`tui-fullscreen-ux-improvements-design.md`](tui-fullscreen-ux-improvements-design.md#9-statusline-下方-agent-tree)。

### 8.1 目标与数据源

Agent strip 让用户无需打开 picker 即可看到正在工作的 subagent、识别 displayed thread，并通过单击直接切换。它从 `AgentNavigationState` 派生纯展示模型，不维护第二份 thread 生命周期状态。

数据来源包括 stable spawn order、`ThreadId`、nickname、role、agent path、running/closed liveness、displayed/primary thread，以及 approval、request-user-input、失败等 attention 状态。

```rust
struct AgentStripItem {
    thread_id: ThreadId,
    label: String,
    status: AgentStripStatus,
    is_displayed: bool,
    is_primary: bool,
}

enum AgentStripStatus {
    Running,
    Waiting,
    NeedsAttention,
    Failed,
    Stopped,
    Closed,
}
```

该模型由单个纯函数构造，便于深度相等测试和快照测试。

### 8.2 包含与排序规则

Agent strip 的逻辑候选集为：

1. Main thread，始终作为返回入口。
2. 所有 `Running` subagent。
3. 所有 `NeedsAttention` 或 `Failed` subagent。
4. Displayed thread，即使它已经 stopped 或 closed。

普通 `Stopped` 和 `Closed` thread 不占用 strip，但保留在 `/subagents` picker 中。候选集去重后按 stable spawn order 排列，Main 固定在首位。

如果候选集中只有 Main，agent strip 整行隐藏，不额外占用 bottom surface 高度。出现第一个 running、attention 或 displayed subagent 后再显示。

### 8.3 状态视觉

| 状态 | 符号 | 样式 | 含义 |
| --- | --- | --- | --- |
| displayed | `[...]` | accent + bold | transcript 正在展示该 thread。 |
| Running | `●` 或低频动画点 | green | agent 正在执行工作。 |
| Waiting | `◌` | dim | thread 可查看但没有活动 turn。 |
| NeedsAttention | `!` | yellow | 存在 approval、问题或用户动作。 |
| Failed | `×` | red | 最近状态为失败。 |
| Stopped | `○` | dim | agent 已停止但仍被展示。 |
| Closed | `•` | dim | thread 已关闭但仍被展示。 |

颜色不是唯一信号。动画遵循 reduced-motion 设置；禁用动画时 Running 使用静态 `●`。

### 8.4 标签与溢出

标签优先使用 Main、agent path 可辨识末段、nickname、role，最后回退为 `Agent` 加稳定短序号。标签不是身份，点击动作始终携带 `ThreadId`。

无法放入一行的条目折叠为 `+N`：

- `N` 是未显示候选数。
- 单击 `+N` 打开 `/subagents` picker，并选中 displayed thread。
- `+N` 具有独立 hit region 和键盘可达路径。
- 不允许出现“不可见但可点击”的截断 item。

### 8.5 点击切换

```text
MouseAction::SelectAgentThread(thread_id)
        ↓
AppEvent::SelectAgentThread(thread_id)
        ↓
select_agent_thread_and_discard_side(...)
```

规则：

- 点击 displayed thread 为幂等 no-op。
- 点击 Main 与 subagent 使用同一选择事件。
- 目标失效时复用 picker 的 liveness refresh 和错误提示。
- Side conversation 切换复用既有 discard 规则。
- Parent-owned thread 仍为 view-only；点击不改变输入权限。
- 切换成功后保存旧 thread viewport state 并恢复目标 thread state；目标首次显示时使用 follow bottom，绝不沿用另一 thread 的 row offset。

### 8.6 切换并发

Thread 切换具有单一 in-flight owner。第一次点击进入 `Switching(target)`；目标显示 pending 样式，但 displayed 标记继续跟随实际画面。切换期间点击不同 thread 时只保留最后目标。旧请求结果不得覆盖更新目标；目标关闭、移除或读取失败时清除 pending 并保持原 displayed thread。

### 8.7 键鼠一致性

Agent strip、`/subagents` 和 `Alt+Left/Right` 使用同一 stable order。点击与 picker Enter 走同一 app event。Footer active-agent label 与 strip displayed item 使用同一 `current_displayed_thread_id()`。

## 9. Transcript 滚动模型

```rust
struct FullscreenViewportState {
    anchor: ViewportAnchor,
    last_layout_revision: TranscriptLayoutRevision,
    last_viewport_height: usize,
    unseen: UnseenContent,
}

enum ViewportAnchor {
    FollowBottom,
    Cell {
        cell_id: TranscriptCellId,
        logical_line: usize,
        grapheme_offset: usize,
    },
}

struct UnseenContent {
    first_cell_id: Option<TranscriptCellId>,
    item_count: usize,
}
```

关键不变量：

1. `FollowBottom` 始终对齐 transcript 尾部。
2. 用户向上滚动后进入 pinned 状态。
3. Pinned 状态下新增内容不移动可见顶部，并累计语义 item 数，不累计对 resize 敏感的 wrapped rows。
4. 回到底部或点击新内容提示时清零当前 thread 计数；切换 thread 不清除其他 thread 的 unseen 状态。
5. 内容缩短和 viewport 变化使用饱和运算并夹取。
6. Modal 打开期间背后的 transcript anchor 不响应滚轮。
7. 绝对 rendered row index 只能是单帧 layout 派生值，不得作为跨帧权威状态。
8. Cell 合并、删除或 backtrack 使 anchor 失效时，优先选择同一 cell 的最近语义位置，其次选择后继 cell，最后夹取到 transcript 边界。
9. Resize、raw/rich 切换、tool result 展开和 anchor 上方内容高度变化后，重新投影语义 anchor，保持可见顶部内容而不是旧行号。

默认 `PageUp` / `PageDown` 滚动半个 viewport；另提供整页 action，使用 `viewport_height - 1`，最少 1 行。滚轮基础距离默认为 3 行，但必须通过统一 scroll accumulator 支持终端放大事件、trackpad 高频事件和小数倍率。快速滚动可选加速，最终位移始终夹取且一个事件只路由到一个 surface。

`auto_scroll = false` 时初次进入 thread 仍显示底部，但后续新增普通内容不自动移动 viewport。Approval、request-user-input 等需要响应的 modal 必须进入可见区域；关闭 modal 后恢复此前 anchor，而不是永久跳到底部。无论配置如何，用户主动滚动到最底部、触发 bottom action 或点击新内容按钮都会进入 `FollowBottom`。

Pinned 状态显示：

```text
↓ N new items · click or <effective bottom binding> to follow
```

整行注册 `FollowTranscriptBottom`。如果只有 active cell 内容增长而没有新增 cell，`item_count` 至少为 1；按钮可根据空间显示 `new output`，不得因 wrap 或 resize 反复改变数字。Transcript 超出 viewport 时可在最右列显示轻量滚动条：单击轨道翻页，拖动 thumb 按比例定位；宽度不足时省略。

Viewport state 默认按 `ThreadId` 保存，使 Main 与各 subagent 往返时恢复各自位置。首次进入新 thread 使用 `FollowBottom`；显式的“切换后总是到底部”可以作为后续配置，但不能通过复用单个全局 row offset 偶然实现。

## 10. 鼠标交互架构

### 10.1 事件与 capture

`TuiEvent::Mouse(MouseEvent)` 保留 kind、button、column、row 和 modifiers。主 fullscreen owner 开启 mouse capture；inline 不常驻 capture。嵌套 alternate-screen owner 只增加深度，最后一个 owner 离开时关闭 capture。外部程序、退出和 panic 路径恢复终端。

### 10.2 每帧 hit map

```rust
struct MouseHitMap {
    frame_id: u64,
    terminal_size: Size,
    regions: Vec<MouseHitRegion>,
}

struct MouseHitRegion {
    rect: Rect,
    layer: InteractionLayer,
    action: MouseAction,
}
```

`MouseAction` 使用稳定业务身份，例如：

```rust
enum MouseAction {
    SelectAgentThread(ThreadId),
    OpenAgentPicker,
    FollowTranscriptBottom,
    ScrollbarTrack(PageDirection),
    ScrollbarThumb,
    SelectPopupItem(PopupItemId),
    PlaceComposerCursor(TextPosition),
    BeginTextSelection(TextPosition),
    ActivateLink(LinkId),
    OpenFilePath(FileLinkId),
    ToggleOutputBlock(OutputBlockId),
}
```

要求：

- Hit map 只在 frame 绘制成功后原子替换。
- Resize 后、下一帧完成前不处理尺寸不匹配的点击。
- Rect 使用绝对终端坐标。
- 动态文本 region 由实际渲染结果产生。
- 不为被截断、覆盖或不可见内容注册区域。
- `mouse_mode = "scroll"` 时只分发 wheel action；`mouse_mode = "off"` 时不分发任何 mouse action。
- `ToggleOutputBlock` 只为存在可获得隐藏内容的 semantic output block 注册。Tool call 与 result 通过稳定 `OutputBlockId` 共同展开，事件层不得按 cell index、指针或相邻行猜测。

### 10.3 交互层级

从高到低：ModalOverlay、Popup、ActiveBottomView、AgentStrip、Composer、TranscriptChrome、TranscriptContent、Background。高层命中后停止传播；modal 存在时低层区域可以不生成。

### 10.4 点击与拖动识别

1. 左键 Down 记录 frame、坐标和 action。
2. 未越过 drag threshold 且左键 Up 命中同一稳定 action 时触发。
3. 中间发生 resize、layer change 或目标消失时取消。
4. 离散动作在 release 时执行，避免按下后拖出仍触发。
5. 双击和三击通过时间、button 和语义 target 识别。
6. Terminal focus lost、进入外部程序、切换 thread、modal layer 变化或 mouse capture 关闭时取消 pressed/drag state。
7. Drag 使用 terminal mouse motion reporting 能力；无法可靠收到 move 或 button-up 时禁用应用内 drag 并显示 native-selection 提示。

### 10.5 区域滚轮路由

| 指针区域 | 行为 |
| --- | --- |
| Modal/pager | 滚动最上层 surface。 |
| Popup list | 滚动 popup viewport。 |
| Transcript | 滚动 transcript。 |
| Agent strip/footer | 转交 transcript，不切换 agent。 |
| Composer | 多行 composer 可滚动时优先，否则转交 transcript。 |

滚轮不得同时滚动两个 surface。

### 10.6 Hover

Hover 可强调 agent、`+N`、popup row、链接和滚动条，并显示无副作用说明。Hover 不得切换 thread、打开 URL、改变 selection 或触发后端请求。Mouse move 按 target 变化合并，避免渲染风暴。

### 10.7 Mouse capability 与原生选择

启动时根据配置、screen reader、TTY、terminal/multiplexer 环境和 mouse protocol 得到 effective mouse mode：

1. Screen reader 或显式 `mouse_mode = "off"`：不启用 capture。
2. Terminal 能转发 wheel 但 click/drag 不可靠：降级为 `scroll`。
3. 完整 mouse reporting 可用：使用 `full`。
4. 运行时 enable/capture 失败：回滚到 `off`，但 fullscreen 和键盘滚动继续工作。

Full 模式必须显示当前终端可用的 native-selection modifier；无法准确识别远端客户端时显示候选键而不是猜测。右键和中键默认交给终端，除非某个 modal 明确定义且平台行为经过验证。

## 11. Composer 与文本鼠标操作

### 11.1 Composer

- 单击根据 textarea 实际 wrap layout 定位到 grapheme boundary。
- 光标不能落入 UTF-8、组合字符或 atomic element 中间。
- 拖动建立 selection；双击选择 word，三击选择逻辑行。
- Shift+click 扩展 selection。
- Attachment、mention 和 paste placeholder 作为不可分割 element。

### 11.2 Transcript selection

```rust
struct TranscriptTextPosition {
    cell_id: TranscriptCellId,
    logical_line: usize,
    grapheme_offset: usize,
}
```

- Selection 可跨 wrapped rows 和 history cells。
- Resize 后按语义位置重新投影。
- 拖到 viewport 边缘时自动滚动。
- Thread 切换、clear 或 cell 删除时清理。
- Mouse release 是否自动复制由 `copy_on_select` 决定，默认关闭。
- 有 selection 时，copy action 复制 selection；`Ctrl+C` 是否绑定 copy 由 effective keymap 决定，不在 selection handler 中硬编码。
- Shift+方向键扩展 selection；到 viewport 边缘后继续滚动。Shift+Home/End 扩展到逻辑行首尾。
- Transcript review 的导航、搜索和 modifier-only key 保留 selection；普通字符输入、Enter 和未带 Shift 的方向键默认清理 selection。
- Esc 执行当前 surface 的既有语义，selection 默认保留；另提供可配置 `selection.clear` action。

### 11.3 Copy 与链接

有 selection 时，标准 copy binding 复制纯文本投影；无 selection 时保留 copy picker。复制不包含布局填充、滚动条或 agent strip。Clipboard backend 应说明实际使用 native tool、tmux buffer 或 OSC 52，并对超长 OSC 52 payload 设硬上限和错误提示。

URL 注册 `ActivateLink(LinkId)`，文件路径注册 `OpenFilePath(FileLinkId)`。单击只聚焦，带平台约定修饰键的单击或键盘确认才激活，并复用既有 URL scheme、信任和确认策略。

- 文件路径在注册 hit region 前解析为 stable target；相对路径绑定产生该 cell 时的 cwd，不使用点击时可能已经变化的 cwd。
- Windows UNC/network path 默认只显示为文本，不注册可激活动作。
- Terminal mouse protocol 无法表达平台 modifier 时不得无条件把普通点击解释为打开；仅允许经过识别和测试的 terminal-specific fallback。
- VS Code 等由宿主提供可靠 link handler 的终端可以不注册应用 action，避免双重打开。
- Down/Up 之间 link revision、cell identity 或 resolved target 变化时取消激活。

## 12. Popup、Picker 与 Overlay

- Hover 行只改变视觉高亮。
- 单击行更新 selection；是否立即接受由 view 类型明确声明。
- Slash 参数、模型、theme 和 agent picker 可单击接受。
- 多选列表点击 checkbox 切换，点击文本只移动 selection。
- Popup 外点击是否等价于 Esc 由 popup 声明；破坏性 popup 禁止 outside-dismiss。
- Pager 支持滚轮、轨道点击、thumb 拖动和文本选择。
- Approval 等有副作用动作只能由明确 release/confirm 触发。
- Modal 出现期间 agent strip 不响应。
- Output block 的 identity、lifecycle grouping、dense spacing、fold state、搜索和 export 语义以专项折叠设计为准。

## 13. 总体架构与模块职责

```text
crossterm EventStream ──▶ TuiEvent ──▶ App input dispatcher
                                             │
                              MouseHitMap + interaction state
                                             │
                    ┌────────────┬───────────┼─────────────┐
                    ▼            ▼           ▼             ▼
                 overlay      agent       composer      transcript

AgentNavigationState ──▶ AgentStripModel ─┐
transcript_cells + active cell ───────────┼── FullscreenLayout
bottom pane ──────────────────────────────┘       │
                                                  ├── FramePlan + damage
                                                  ├── complete next buffer
                                                  └── complete MouseHitMap
                                                            │
presented buffer ────────────────────────────────────────────┤
                                                            ▼
                                           incremental diff / full repaint
                                                            │
                                             synchronized terminal commit
```

| 模块 | 职责 |
| --- | --- |
| config/protocol | Render、mouse、repaint、auto-scroll 配置、默认值与 schema。 |
| app/fullscreen | Viewport、完整 layout、frame plan、模式转换。 |
| app/agent navigation | Stable thread 顺序、metadata 与 displayed thread。 |
| agent strip | 纯展示模型、响应式布局、render 与 hit regions。 |
| mouse interaction | Press/release/drag/hover 状态机和 action 分发。 |
| chatwidget/bottom pane | Active transcript、composer、popup 与 footer。 |
| tui event stream | Crossterm 事件映射。 |
| terminal lifecycle | Alternate screen、mouse capture、capability、restore。 |
| custom terminal | 双 buffer、cell diff、full repaint、同步提交和 presented-frame 基线。 |
| pager overlay | Overlay 自有滚动、选择和 hit regions。 |

Agent strip 和 mouse state machine 应位于独立模块，不直接扩张大型编排文件。

## 14. 每帧与增量渲染

### 14.1 “增量”的三个层次

| 层次 | 目标 | 首期策略 |
| --- | --- | --- |
| Transcript 物化 | 不为不可见历史构造 wrapped `Line` | 高度索引定位可见 cells，只物化 viewport + overscan。 |
| Logical frame 构造 | 降低 widget/layout CPU | 首期完整构造可见屏幕；profile 后再引入 damage-guided partial composition。 |
| Terminal 提交 | 减少终端 I/O、闪烁和吞吐压力 | 比较双 buffer，只提交变化 cell；不变化的 frame 可以零 cell 输出。 |

“每帧只渲染变动”在本设计中首先保证 terminal output 增量，而不是要求首期只调用变化 widget。仓库的 `custom_terminal` 已要求 render callback 完整绘制当前 frame，并通过前后 buffer diff 输出变化 cell；fullscreen 必须复用该抽象，不另建一套 ANSI diff。

对整个 logical frame 调用 `Clear.render(...)` 只是把下一 buffer 的默认 cell 写完整，不等于每帧向真实终端发送 clear sequence。只有 diff 发现 cell 变化，或者 baseline 被显式 invalidated，backend 才写出更新。

### 14.2 Frame transaction

```rust
struct PresentedFrame {
    frame_id: u64,
    terminal_size: Size,
    layout_revision: u64,
    buffer: Buffer,
    hit_map: MouseHitMap,
}

enum RepaintDecision {
    Incremental,
    Full(FullRepaintReason),
}

enum FullRepaintReason {
    FirstFrame,
    Resize,
    EnteredAlternateScreen,
    ReturnedFromExternalProgram,
    OutOfBandTerminalWrite,
    BackendError,
    TerminalCompatibility,
    UserForced,
}
```

每个 draw 是一个事务：

1. 合并可丢弃的 frame request、hover 和 streaming revision，只消费最新应用状态。
2. 快照 terminal size、theme、displayed thread、transcript revision、bottom-pane revision 和 effective capabilities。
3. 选择最高 interaction layer 并计算完整 layout；layout 结果同时供 render 与 hit map 使用。
4. 用语义 viewport anchor 和高度索引确定可见 finalized cells、active cell 和 overscan。
5. 构造完整下一 buffer、完整 cursor state 和完整 `MouseHitMap`。首期所有可见 surface 都参与构帧。
6. 根据 repaint mode、baseline validity 和 terminal profile 选择 incremental diff 或 full repaint。
7. 在 synchronized-output 边界内排队 cell updates、style/link reset、cursor state 并只 flush 一次。
8. 只有 backend flush 成功后，下一 buffer 才晋升为 presented buffer，同时原子发布对应 hit map 和 frame id。
9. 任一步失败都不发布 hit map。若 terminal 可能已经收到部分字节，则丢弃 diff baseline，下次必须 full repaint。

终端无法提供真正的跨进程原子提交；这里的“事务”保证的是应用内基线、hit map 和提交结果一致。Synchronized output 用于减少中间状态可见性，但不能代替错误恢复。

### 14.3 Cell diff 规则

增量提交比较同尺寸、同 viewport origin 的 presented buffer 和 next buffer：

- 相同 cell 不输出；变化 cell 输出绝对坐标、symbol、foreground/background 和 modifiers。
- 连续 cell 尽量顺序写入，避免重复 cursor move 和 style escape。
- 行尾变为空白时可以使用 clear-to-end，但必须保留该行目标 background。
- Wide glyph 缩短或消失时必须覆盖旧 continuation cells；grapheme 和 forced-width cell 不得残留半个字符。
- OSC 8 link 边界是提交状态的一部分；目标变化或行尾 clear 前必须关闭旧 link。
- 每批结束恢复默认 style/link state；cursor visibility、shape 和 position 独立比较并提交。
- `CellDiffOption::AlwaysUpdate` 等显式标记优先于 equality，用于终端兼容或 out-of-band 内容覆盖。
- Terminal size 或 viewport origin 不同的 buffer 禁止直接 diff，必须 full repaint。

即使只改变 spinner 的一个 glyph，layout 和完整 next buffer 仍然正确，terminal output 只包含该 glyph、必要的 style/cursor state。滚动一行通常会改变 transcript viewport 的大部分 cell，因此产生大范围 diff 是正确行为，不承诺滚动只发送一行。

首期不使用 terminal scroll-region/insert-line 指令优化 transcript 滚动。这些指令在 tmux、ConPTY、overlay、wide glyph 和 out-of-band write 下更难维护屏幕真值；只有 profiling 证明 cell diff 不足时再作为独立阶段设计。

### 14.4 Damage-guided partial composition

完整 logical frame 构造正确后，可以在不改变 terminal diff 语义的前提下增加第二阶段优化：

```rust
enum SurfaceId {
    Transcript,
    TranscriptChrome,
    AgentStrip,
    Composer,
    Footer,
    Popup,
    Overlay,
}

struct FrameDamage {
    dirty_surfaces: EnumSet<SurfaceId>,
    dirty_rects: Vec<Rect>,
    layout_changed: bool,
}
```

- Layout pass 始终完整执行；只有 render pass 可以跳过未变化 surface。
- Draft buffer 从 presented buffer 的完整副本开始，先清除旧 rect 与新 rect 的 union，再重绘 dirty surface。
- Surface rect、z-order、theme、terminal width、overlay layer 或 text wrap 变化视为 layout damage，至少重绘受影响 surface 及其覆盖关系。
- Streaming cell 文本变化但高度不变时可只 damage active cell rect；高度变化可能移动 viewport 内容，升级为整个 Transcript damage。
- Composer cursor blink、agent spinner 和 hover 只 damage 旧/新 rect；动画 frame request 按 cadence 合并。
- Hit map 首期仍从完整 layout 重建。只有证明它是瓶颈后，才允许按 surface 合并 regions。
- 无法证明旧 rect 完整、surface 具有透明背景、或 z-order 未变时必须升级为 full logical-frame composition。

Damage 是 CPU 优化提示，不是正确性状态。遗漏 damage 最坏会导致 logical buffer 陈旧，因此该阶段必须有“完整构帧结果 vs partial composition 结果”的随机差分测试后才能启用。

### 14.5 Full repaint 与 baseline 失效

`fullscreen_repaint = "auto"` 默认使用增量提交，但下列情况至少执行一次 full repaint：

- 首帧、resize、alternate-screen 重新进入或 viewport origin 变化。
- 外部编辑器/程序、native scrollback review、shell clear 或任何绕过 buffer 的 terminal write 返回后。
- Backend write/flush 失败，无法确认终端实际接收了哪些 cell。
- Terminal focus 恢复且 capability profile 表明宿主可能清除或改写屏幕。
- 用户触发 redraw action 或检测到 terminal clear。

已知会错误合并 positioned writes 的 terminal profile 可以在 `auto` 下选择持续 full repaint。`full` 模式仍走相同完整 next buffer 和 hit map，只跳过 equality diff 并写满 viewport；它不是另一条 UI 渲染路径。`incremental` 强制模式发生 backend error 后仍必须做一次恢复性 full repaint，否则没有可信 baseline。

布局计算和 hit map 构建必须共享结果，不得独立重算截断坐标。

## 15. 模式转换与 Scrollback

### 15.1 Inline → Fullscreen

先计算 effective capabilities 并拒绝 screen reader、非 TTY、alternate screen 被禁用或已知不兼容环境。保存原配置值、inline viewport 和 terminal owner state，再持久化目标配置并检查覆盖；清空待写 inline history；进入 alternate screen，根据 effective mouse mode 开启 capture；重置 hover、pressed target 和 hit map；按当前 thread 的 viewport state 请求 full repaint。

模式转换只有在首帧 backend flush 成功后才完成。任一终端步骤失败时恢复 terminal、运行时模式和原配置值；补偿性配置回写也失败时记录 safe-mode marker，使下一次启动优先 inline 并解释原因。

### 15.2 Fullscreen → Inline

持久化配置并检查覆盖；清理 mouse state 和 selection；关闭 capture 并离开 alternate screen；按有效宽度从 transcript 源分块重建 native scrollback。Agent strip 和 UI chrome 不写入 scrollback。

长 transcript 写回必须有进度、backend backpressure 和硬上限策略，不能一次构造第二份完整 `Vec<Line>`。失败时保持已恢复的 inline terminal 安全状态并提示 transcript 可通过 export 获取；不得为了回到 fullscreen 而重复写入已经提交的 scrollback。

### 15.3 Fullscreen history 所有权

Fullscreen 中 history cell 只进入 source transcript。新增、stream consolidation、raw/rich 切换、backtrack、compaction 和 resize 使用 source-backed redraw。Compaction 改变模型上下文但不删除用户仍可审阅的既有 transcript；如果历史按需分页，搜索和 native-scrollback export 必须能请求完整范围。

Thread 切换清理 pressed/drag、hover 和 selection，保存旧 thread viewport state 并恢复目标 thread state。目标 thread 首次显示时默认 follow bottom；已访问 thread 不因往返切换丢失 pinned anchor。

### 15.4 临时 native scrollback review

Transcript review 中的 `[` 与永久切回 inline 是不同操作：它临时离开 alternate screen、分块写入当前 transcript 并将 terminal event owner 交给 native scrollback。退出 review 时重新进入 alternate screen、重新探测尺寸、使 presented baseline 失效并 full repaint。临时 review 不修改 `tui.render_mode`，也不改变 follow/selection/thread 状态。

## 16. Alternate Screen 生命周期

`alt_screen_depth` 表示 owner 数：0→1 时保存 inline viewport 并进入；嵌套 owner 只增加深度；1→0 时关闭 capture、离开并恢复 viewport。主 fullscreen 与 transcript/diff/approval overlay 可安全嵌套。

运行外部程序时暂停 event stream，保存 depth/capture，临时恢复终端，程序结束后恢复 owner 状态、清理缓冲输入并复查尺寸。

正常退出和 panic 的恢复目标包括 mouse capture、alternate scroll/screen、cursor、keyboard enhancement、bracketed paste、raw mode、stderr 和 event stream。

Terminal focus lost、Unix suspend/resume、Windows console control event 和宿主触发 clear 应有显式状态转换。Resume 或检测到 out-of-band screen change 后不能继续使用旧 presented buffer，必须清理 pointer state 并 full repaint。

### 16.1 启动健康与自动回退

因保存配置而自动进入 fullscreen 的启动流程在进入 alternate screen 前写入 `starting` marker，包含应用版本和尝试次数。满足以下任一条件后标记成功并清零同版本失败计数：

- 首帧成功提交后持续运行一个短稳定窗口。
- 首帧成功提交后由用户正常 `/exit`、Ctrl+C 或 Ctrl+D 退出。

进程下次启动时若发现未完成 marker，记为一次失败：第一次显示诊断并允许下次重试；同版本连续第二次失败后忽略保存的 fullscreen preference，使用 inline，直到版本变化或用户显式执行 `/tui fullscreen`。显式 CLI 强制可以绕过自动回退，但仍不修改失败计数。

`/tui` 查询必须显示 requested mode、effective mode、capability downgrade、repaint mode 和 failed-start fallback 原因。

## 17. 并发与一致性

- Mouse event 只使用最后成功 frame 的 hit map。
- Frame request 按状态 revision 合并；渲染进行中到达的新事件只触发下一帧，不排队保存中间 logical frame。
- Presented buffer、cursor state、frame id 和 hit map 作为一个提交结果推进；不得在 backend flush 前单独 swap buffer 或发布 hit map。
- Backend error 后 baseline 标记 invalid；恢复帧完成前忽略依赖坐标的 click，键盘事件仍按当前应用状态处理。
- Hover 可丢弃；click、selection end 和 thread switch 不可重复执行。
- Agent upsert 更新 metadata，不改变 stable order。
- Delayed running event 不得复活 closed thread。
- Displayed 标记跟随屏幕事实，不跟随未完成切换目标。
- 快速滚轮累加并夹取；mouse move 合并。
- Drag 期间流式增长不改变 selection anchor 身份。
- Agent 快速点击只保留最后目标，避免并行 replay。

## 18. 错误处理

| 失败点 | 行为 |
| --- | --- |
| 配置写入/覆盖 | 保持有效模式并解释原因。 |
| Alternate screen/capture | 回滚 inline 并恢复终端。 |
| 首帧或模式转换失败 | 补偿性恢复配置并记录 failed-start marker。 |
| Incremental backend write/flush | 不发布 frame/hit map，使 baseline 失效，下次 full repaint。 |
| Synchronized output 不支持 | 保持相同 buffer diff，退化为普通单次 flush。 |
| Full repaint 仍失败 | 保留 terminal restore 优先级，停止 fullscreen draw 并回退 inline。 |
| Agent 目标不存在 | 刷新 liveness，保持 displayed thread。 |
| Thread 读取失败 | 清除 pending switch，保留原画面。 |
| Clipboard/URL/file | 保留 UI 状态并显示非阻塞错误。 |
| Search/export 历史分页失败 | 保留现有结果和 anchor，标出未搜索/导出的范围。 |
| Hit map 过期 | 忽略事件并请求重绘。 |
| Drag 中 resize | 取消 pointer capture；语义 selection 可保留。 |

错误路径不得 click-through、重复提交或产生模型输入。

## 19. 性能设计

- Transcript cache key 为 `(cell_id, width, render_mode, revision)`。
- 保存 cell 高度前缀和，用二分定位可见 cell。
- 只物化 viewport、selection 跨越区和少量 overscan。
- Active streaming cell revision 不使 finalized cache 失效。
- Wrapped-row cache 使用按字节计费的 LRU 和硬上限；单个超长 cell 分段物化，不允许绕过全局预算。
- Presented/draft screen buffer 空间为 `O(width × height)`；不得按 transcript 长度保存历史 screen buffer。
- 首期完整 logical-frame composition 为 `O(visible cells + width × height)`；terminal output 为 `O(changed cells)`。Damage-guided composition 只有 profile 证明构帧 CPU 是瓶颈后才启用。
- Incremental diff 自身扫描全 viewport 是可接受的有界成本；不得用随 transcript 长度增长的 diff 数据结构替代。
- Agent strip 只在 metadata、attention、displayed thread 或宽度变化时重算布局。
- Hit regions 数量与可见交互元素相关，不与完整 transcript 行数相关。
- Mouse move 按 target 去重，drag auto-scroll 使用 frame cadence。
- Mouse handler 不执行阻塞 I/O。
- Frame request coalescing 只保留最新状态；高频 streaming、spinner 和 hover 不得形成无界帧队列。
- 记录不含用户文本的诊断指标：frame build/diff/flush 耗时、visible/materialized cell 数、changed cell 数、输出字节、full repaint reason 和 dropped/coalesced frame 数。

在 fullscreen 成为默认候选前必须为典型终端尺寸和长 transcript 定义性能门槛，至少覆盖 idle frame、单字符 streaming、spinner、半页滚动、resize、overlay 打开和 forced full repaint。指标分别衡量 CPU 构帧和 terminal bytes，避免“只发送少量 cell”掩盖每帧仍物化完整历史的问题。

## 20. 安全、可访问性与兼容性

- Agent metadata 过滤控制字符，不新增网络请求或模型上下文。
- 点击切换不提交消息、不改变权限。
- Hover 无副作用；链接复用信任策略；clipboard 只写显式复制内容。
- Hit action 携带稳定 ID，不执行显示文本拼接出的命令。
- 所有鼠标动作有键盘等价路径。
- 状态同时使用符号、边界和颜色。
- Reduced motion 禁用 spinner。
- 极小终端优先保留 composer/modal，再压缩 strip 和 transcript。
- Windows、macOS、Linux 使用 crossterm 绝对坐标，但 capability 和 workaround 可以因 terminal host 不同。
- Screen reader 默认强制 inline；除非存在经过端到端验证的 fullscreen accessibility mode。
- Mouse capture 不可靠时按 `full → scroll → off` 降级，键盘能力保持完整。
- `--no-alt-screen` 保留完整 inline 路径。

### 20.1 Terminal capability matrix

| 环境 | Fullscreen | Incremental | Mouse | 策略 |
| --- | --- | --- | --- | --- |
| 常规本地 terminal | 支持 | 默认 | capability 决定 | 使用 synchronized output（若支持）和 cell diff。 |
| Windows Terminal / ConPTY | 支持 | `auto` 可降级 | 支持 | 检测残影风险；提供持续 full repaint。 |
| 常规 tmux | 支持 | 支持 | 依赖 tmux mouse mode | 缺少 mouse mode 时提示并保留键盘滚动；同步输出取决于 tmux 能力。 |
| iTerm2 `tmux -CC` | 默认禁用 | 不适用 | 不可靠 | 回退 inline 并说明原因，除非显式诊断 override。 |
| JetBrains terminal | 支持 | 支持 | 需事件归一化 | 限制高频 wheel、过滤已知伪方向事件；不套用其他终端倍率。 |
| VS Code/xterm.js | 支持 | 支持 | 支持 | 可把 URL/file activation 交给宿主，避免双重处理。 |
| SSH / GNU screen | 条件支持 | 支持 | 可能降级 | 远端无法识别客户端时保守提示；clipboard 可用 OSC 52 且有长度上限。 |
| 非 TTY / screen reader | 禁用 | 不适用 | 关闭 | 使用 inline/非交互输出。 |

Capability 识别错误不能成为正确性前提：用户始终可以强制 inline、关闭 mouse 或启用 full repaint。Terminal-specific workaround 位于 capability/terminal 模块，不散落在 widget 中。

## 21. 测试设计

### 21.1 状态与布局

- Follow/pinned/page/jump/unseen 不变量。
- Semantic cell anchor 在 resize、wrap、collapse、prepend 和 consolidation 后保持可见内容。
- Auto-scroll off、modal 强制可见和关闭 modal 后 anchor 恢复。
- Agent 候选过滤、stable order、状态优先级和 overflow。
- Main、displayed、attention、running 的响应式取舍。
- Thread switch coalescing 状态机。
- Press/release、drag threshold、double click、stale frame。

### 21.2 快照与 hit map

- 宽屏、窄屏、极小高度、Unicode label、多 agent 状态。
- Hover、pressed、pending switch、selected、`+N`。
- 新内容提示、selection、scrollbar 和 composer popup。
- Transcript search query、match、无结果和分页未加载状态。
- 每个可见 agent Rect 与文本一致。
- 截断 item 不可点击；`+N` 不误选相邻 item。
- Overlay 覆盖背后 regions；resize 使旧 map 失效。
- 双宽字符和非零 area origin 坐标准确。

### 21.3 Buffer diff 与 frame transaction

- 相同前后 buffer 输出零 cell update；单 cell、连续 cell 和行尾清理产生最小且正确的命令。
- Wide glyph 变窄、组合字符、背景色空白、modifier 和 OSC 8 link 不残留。
- Resize、viewport origin 变化、alternate-screen 重入和 out-of-band write 强制 full repaint。
- Incremental 与 full repaint 在 reference virtual terminal 上得到相同最终 screen。
- Backend 在 write、flush、cursor 和 style reset 各阶段失败时不晋升 presented frame 或 hit map；下一成功帧 full repaint。
- Synchronized output 可用和不可用时最终 screen 一致。
- 随机状态序列比较完整 logical-frame composition 与 damage-guided partial composition 的 buffer、cursor 和 hit map 深度相等。
- Frame coalescing 不丢失最后 revision，不形成无界队列。

### 21.4 行为与生命周期

- 点击 agent 与 picker 发送同一 `SelectAgentThread(ThreadId)`。
- 点击 displayed agent 不发重复请求。
- 失效目标保持原 transcript；切换清理 selection 并按 `ThreadId` 保存/恢复 viewport。
- Modal 激活时 agent 点击无效。
- Transcript、popup、pager、composer 滚轮路由唯一。
- Text selection 跨 cell、resize 和 auto-scroll；copy 不含 chrome。
- Link/file 只在安全手势后激活；UNC path 不注册 action。
- Collapsed output block 只有存在隐藏内容时可切换；started/result 共享 stable block identity，展开后 semantic anchor 保持。
- Transcript review 搜索、match 跳转、prompt 跳转、native scrollback 和 editor export。
- Alternate-screen owner、外部程序、退出和 panic 正确恢复。
- Fullscreen/inline 往返不重复或丢失 transcript。
- Failed-start marker、连续失败自动回退和显式重试。

### 21.5 终端集成矩阵

使用可控 virtual terminal 覆盖所有自动化屏幕断言；在 Linux/macOS/Windows CI 或定期 smoke 中覆盖本地 terminal backend、ConPTY、tmux mouse on/off、synchronized output on/off 和 resize。JetBrains、iTerm2 `tmux -CC`、VS Code link delegation、SSH/OSC 52 作为带版本记录的人工或专用 harness 验收项。

每个兼容性测试记录 terminal host、版本、multiplexer、TERM、mouse mode、keyboard protocol 和 repaint mode。测试失败报告不得包含 transcript 用户文本。

## 22. 验收标准

- Inline 默认行为与 native scrollback 兼容。
- Fullscreen 固定 bottom surface，transcript follow/pinned 正确。
- Fullscreen 提供 transcript review、搜索、prompt/match 跳转以及 native scrollback/editor escape hatch。
- Agent strip 展示 Main、running、attention 和 displayed thread。
- Agent strip 与 picker 使用同一 stable order 和 `ThreadId`。
- 可见 agent 可单击切换，并有键盘等价路径。
- Narrow layout 不产生不可见但可点击区域。
- Modal、popup、strip、composer 与 transcript 无 click-through。
- Text selection、copy 和 link activation 遵循安全规则。
- 默认完整构造 logical frame，正常帧只向终端提交变化 cell；无变化帧不重写 viewport。
- Resize、外部程序、out-of-band write 和 backend error 后使用 full repaint 恢复可信 baseline。
- Forced full repaint 与 incremental 在相同状态下得到完全一致的 screen、cursor 和 hit map。
- 长 transcript 的物化、render cache、screen buffer、hit map 和 frame queue 都有硬上限或与 viewport 成比例。
- Screen reader、mouse failure、tmux/ConPTY 等环境按 capability matrix 可解释降级。
- Overlay 嵌套、外部程序、退出和 panic 正确恢复终端。
- 连续 fullscreen 启动失败不会让用户永久卡在损坏启动路径。
- 返回 inline 后 transcript 不丢失、不重复。
- 配置、状态、渲染、hit map、行为和生命周期有自动化覆盖。
