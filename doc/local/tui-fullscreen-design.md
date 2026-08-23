# TUI 全屏交互设计

## 1. 文档目的

本文定义 Codex TUI 全屏会话界面的完整目标架构，包括：

- inline 与 fullscreen 两种渲染模式。
- 固定底部输入区和可滚动会话历史。
- alternate screen、终端恢复和原生 scrollback 协调。
- 键盘与鼠标的统一输入模型。
- 底部工作中 subagent 列表及鼠标点击切换。
- overlay、popup、文本选择、链接和 composer 的鼠标行为。
- 状态一致性、错误处理、性能、安全和测试要求。

本文是独立设计规范，不依赖开发历史或提交记录。实现状态单独记录在 `doc/local/tui-fullscreen-implementation-status.md`。

## 2. 背景

Inline TUI 将完成的历史内容写入终端原生 scrollback，并在终端底部维护动态 viewport 来显示 active cell、composer 和状态行。它保留了终端原生选择与回滚体验，但应用难以稳定控制以下行为：

- composer 始终固定在屏幕底部。
- 会话历史按页滚动和精确跳转。
- 用户离开底部后的新内容提示与自动跟随。
- 鼠标命中、点击、拖动和区域化滚动。
- 多个 subagent 的持续状态展示与快速切换。
- resize、流式输出、overlay 与 scrollback 之间的单一所有权。

Fullscreen TUI 使用 alternate screen，由应用拥有完整屏幕、viewport 和鼠标输入。它以固定 bottom surface 为交互中心，上方 transcript 独立滚动，并在 bottom surface 中持续展示正在工作的 subagent。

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

## 4. 范围

### 4.1 包含

- `[tui].render_mode` 配置与 `/tui` 命令。
- 全屏 transcript、fixed bottom surface 和自动跟随。
- 键盘翻页、跳转、鼠标滚轮和滚动条拖动。
- 每帧 mouse hit map 与分层事件路由。
- 底部 agent strip、状态指示、溢出布局和点击切换。
- Popup/list 行点击、composer 光标定位和文本选择。
- Transcript 文本选择、复制、链接激活和新内容提示点击。
- Overlay 与主全屏界面的 alternate-screen 嵌套。
- 从 fullscreen 返回 inline 时重建终端 scrollback。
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

## 6. 用户入口

### 6.1 配置

```toml
[tui]
render_mode = "fullscreen"
```

| 值 | 行为 |
| --- | --- |
| `inline` | 默认值。完成的会话历史进入终端原生 scrollback。 |
| `fullscreen` | 主会话在 alternate screen 内由应用全屏渲染。 |

Fullscreen 依赖 alternate screen。`--no-alt-screen` 或 `tui.alternate_screen = "never"` 对 fullscreen 具有否决权；发生冲突时使用 inline 并显示原因。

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

## 7. 屏幕组成

### 7.1 宽屏布局

```text
┌──────────────────────────────────────────────────────────────────┐
│ transcript                                                       │
│                                                                  │
│ active response / command output                                 │
│                                                                  │
│ ↓ 12 new rows · click or Ctrl+End to follow                      │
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

Approval、request-user-input、picker 或其他 modal bottom view 激活时，agent strip 可以隐藏以保证主要交互空间。已隐藏 strip 不注册 hit region。Composer popup 向上扩展，只改变 bottom surface 高度，不改变 transcript 数据。

## 8. Agent strip 设计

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
- 切换成功后 transcript 恢复 follow bottom，避免沿用前一 thread 的 row offset。

### 8.6 切换并发

Thread 切换具有单一 in-flight owner。第一次点击进入 `Switching(target)`；目标显示 pending 样式，但 displayed 标记继续跟随实际画面。切换期间点击不同 thread 时只保留最后目标。旧请求结果不得覆盖更新目标；目标关闭、移除或读取失败时清除 pending 并保持原 displayed thread。

### 8.7 键鼠一致性

Agent strip、`/subagents` 和 `Alt+Left/Right` 使用同一 stable order。点击与 picker Enter 走同一 app event。Footer active-agent label 与 strip displayed item 使用同一 `current_displayed_thread_id()`。

## 9. Transcript 滚动模型

```rust
struct FullscreenViewportState {
    anchor: ViewportAnchor,
    last_content_height: usize,
    last_viewport_height: usize,
    unseen_rows: usize,
}

enum ViewportAnchor {
    FollowBottom,
    Row(usize),
    Cell { cell_id: TranscriptCellId, intra_cell_row: usize },
}
```

关键不变量：

1. `FollowBottom` 始终对齐 transcript 尾部。
2. 用户向上滚动后进入 pinned 状态。
3. Pinned 状态下新增内容不移动可见顶部，并累计 `unseen_rows`。
4. 回到底部、点击新内容提示或切换 thread 时清零计数。
5. 内容缩短和 viewport 变化使用饱和运算并夹取。
6. Modal 打开期间背后的 transcript anchor 不响应滚轮。

键盘翻页使用 `viewport_height - 1`，最少 1 行；滚轮默认每 notch 移动 3 行。

Pinned 状态显示：

```text
↓ N new rows · click or Ctrl+End to follow
```

整行注册 `FollowTranscriptBottom`。Transcript 超出 viewport 时可在最右列显示轻量滚动条：单击轨道翻页，拖动 thumb 按比例定位；宽度不足时省略。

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
}
```

要求：

- Hit map 只在 frame 绘制成功后原子替换。
- Resize 后、下一帧完成前不处理尺寸不匹配的点击。
- Rect 使用绝对终端坐标。
- 动态文本 region 由实际渲染结果产生。
- 不为被截断、覆盖或不可见内容注册区域。

### 10.3 交互层级

从高到低：ModalOverlay、Popup、ActiveBottomView、AgentStrip、Composer、TranscriptChrome、TranscriptContent、Background。高层命中后停止传播；modal 存在时低层区域可以不生成。

### 10.4 点击与拖动识别

1. 左键 Down 记录 frame、坐标和 action。
2. 未越过 drag threshold 且左键 Up 命中同一稳定 action 时触发。
3. 中间发生 resize、layer change 或目标消失时取消。
4. 离散动作在 release 时执行，避免按下后拖出仍触发。
5. 双击和三击通过时间、button 和语义 target 识别。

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
- Mouse release 不自动复制。

### 11.3 Copy 与链接

有 selection 时，标准 copy binding 复制纯文本投影；无 selection 时保留 copy picker。复制不包含布局填充、滚动条或 agent strip。

链接注册 `ActivateLink(LinkId)`。单击只聚焦，带平台约定修饰键的单击或键盘确认才激活，并复用既有 URL scheme、信任和确认策略。

## 12. Popup、Picker 与 Overlay

- Hover 行只改变视觉高亮。
- 单击行更新 selection；是否立即接受由 view 类型明确声明。
- Slash 参数、模型、theme 和 agent picker 可单击接受。
- 多选列表点击 checkbox 切换，点击文本只移动 selection。
- Popup 外点击是否等价于 Esc 由 popup 声明；破坏性 popup 禁止 outside-dismiss。
- Pager 支持滚轮、轨道点击、thumb 拖动和文本选择。
- Approval 等有副作用动作只能由明确 release/confirm 触发。
- Modal 出现期间 agent strip 不响应。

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
transcript_cells + active cell ───────────┼── FullscreenFrame
bottom pane ──────────────────────────────┘       │
                                                  ├── terminal buffer
                                                  └── MouseHitMap
```

| 模块 | 职责 |
| --- | --- |
| config/protocol | `TuiRenderMode`、默认值与 schema。 |
| app/fullscreen | viewport、frame 组合、模式转换。 |
| app/agent navigation | Stable thread 顺序、metadata 与 displayed thread。 |
| agent strip | 纯展示模型、响应式布局、render 与 hit regions。 |
| mouse interaction | Press/release/drag/hover 状态机和 action 分发。 |
| chatwidget/bottom pane | Active transcript、composer、popup 与 footer。 |
| tui event stream | Crossterm 事件映射。 |
| terminal lifecycle | Alternate screen、mouse capture、restore。 |
| pager overlay | Overlay 自有滚动、选择和 hit regions。 |

Agent strip 和 mouse state machine 应位于独立模块，不直接扩张大型编排文件。

## 14. 每帧渲染流程

1. 获取终端尺寸和有效 render mode。
2. 选择最高 interaction layer并决定 agent strip 可见性。
3. 构造 `AgentStripModel`。
4. 计算 agent strip、composer/active view 和 footer 高度。
5. 将剩余高度分配给 transcript。
6. 渲染 finalized cells 和 active cell。
7. 根据 viewport anchor 截取可见行。
8. 绘制 transcript、selection、新内容提示和滚动条。
9. 绘制 agent strip并注册 item hit regions。
10. 绘制 composer、popup、footer 和 overlay，注册高层 regions。
11. 提交 terminal frame。
12. 原子发布对应 `MouseHitMap`。

布局计算和 hit map 构建必须共享结果，不得独立重算截断坐标。

## 15. 模式转换与 Scrollback

### 15.1 Inline → Fullscreen

验证 alternate screen，持久化配置并检查覆盖；清空待写 inline history；进入 alternate screen并开启 capture；重置 viewport、selection、hover、pressed target 和 hit map；请求完整重绘。任一终端步骤失败时回滚 inline。

### 15.2 Fullscreen → Inline

持久化配置并检查覆盖；清理 mouse state 和 selection；关闭 capture并离开 alternate screen；按有效宽度从 transcript 源重建 native scrollback。Agent strip 和 UI chrome 不写入 scrollback。

### 15.3 Fullscreen history 所有权

Fullscreen 中 history cell 只进入 source transcript。新增、stream consolidation、raw/rich 切换、backtrack 和 resize 使用 source-backed redraw。Thread 切换清理旧 viewport、unseen counter 和 selection，新 thread 默认 follow bottom。

## 16. Alternate Screen 生命周期

`alt_screen_depth` 表示 owner 数：0→1 时保存 inline viewport并进入；嵌套 owner 只增加深度；1→0 时关闭 capture、离开并恢复 viewport。主 fullscreen 与 transcript/diff/approval overlay 可安全嵌套。

运行外部程序时暂停 event stream，保存 depth/capture，临时恢复终端，程序结束后恢复 owner 状态、清理缓冲输入并复查尺寸。

正常退出和 panic 的恢复目标包括 mouse capture、alternate scroll/screen、cursor、keyboard enhancement、bracketed paste、raw mode、stderr 和 event stream。

## 17. 并发与一致性

- Mouse event 只使用最后成功 frame 的 hit map。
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
| Alternate screen/capture | 回滚 inline并恢复终端。 |
| Agent 目标不存在 | 刷新 liveness，保持 displayed thread。 |
| Thread 读取失败 | 清除 pending switch，保留原画面。 |
| Clipboard/URL | 保留 UI 状态并显示非阻塞错误。 |
| Hit map 过期 | 忽略事件并请求重绘。 |
| Drag 中 resize | 取消 pointer capture；语义 selection 可保留。 |

错误路径不得 click-through、重复提交或产生模型输入。

## 19. 性能设计

- Transcript cache key 为 `(cell_id, width, render_mode, revision)`。
- 保存 cell 高度前缀和，用二分定位可见 cell。
- 只物化 viewport、selection 跨越区和少量 overscan。
- Active streaming cell revision 不使 finalized cache 失效。
- Agent strip 只在 metadata、attention、displayed thread 或宽度变化时重算布局。
- Hit regions 数量与可见交互元素相关，不与完整 transcript 行数相关。
- Mouse move 按 target 去重，drag auto-scroll 使用 frame cadence。
- Mouse handler 不执行阻塞 I/O。

## 20. 安全、可访问性与兼容性

- Agent metadata 过滤控制字符，不新增网络请求或模型上下文。
- 点击切换不提交消息、不改变权限。
- Hover 无副作用；链接复用信任策略；clipboard 只写显式复制内容。
- Hit action 携带稳定 ID，不执行显示文本拼接出的命令。
- 所有鼠标动作有键盘等价路径。
- 状态同时使用符号、边界和颜色。
- Reduced motion 禁用 spinner。
- 极小终端优先保留 composer/modal，再压缩 strip 和 transcript。
- Windows、macOS、Linux 统一使用 crossterm 坐标。
- Mouse capture 不可靠时可禁用鼠标增强，键盘能力保持完整。
- `--no-alt-screen` 保留完整 inline 路径。

## 21. 测试设计

### 21.1 状态与布局

- Follow/pinned/page/jump/unseen 不变量。
- Agent 候选过滤、stable order、状态优先级和 overflow。
- Main、displayed、attention、running 的响应式取舍。
- Thread switch coalescing 状态机。
- Press/release、drag threshold、double click、stale frame。

### 21.2 快照与 hit map

- 宽屏、窄屏、极小高度、Unicode label、多 agent 状态。
- Hover、pressed、pending switch、selected、`+N`。
- 新内容提示、selection、scrollbar 和 composer popup。
- 每个可见 agent Rect 与文本一致。
- 截断 item 不可点击；`+N` 不误选相邻 item。
- Overlay 覆盖背后 regions；resize 使旧 map 失效。
- 双宽字符和非零 area origin 坐标准确。

### 21.3 行为与生命周期

- 点击 agent 与 picker 发送同一 `SelectAgentThread(ThreadId)`。
- 点击 displayed agent 不发重复请求。
- 失效目标保持原 transcript；切换重置 viewport/selection。
- Modal 激活时 agent 点击无效。
- Transcript、popup、pager、composer 滚轮路由唯一。
- Text selection 跨 cell、resize 和 auto-scroll；copy 不含 chrome。
- Link 只在安全手势后激活。
- Alternate-screen owner、外部程序、退出和 panic 正确恢复。
- Fullscreen/inline 往返不重复或丢失 transcript。

## 22. 验收标准

- Inline 默认行为与 native scrollback 兼容。
- Fullscreen 固定 bottom surface，transcript follow/pinned 正确。
- Agent strip 展示 Main、running、attention 和 displayed thread。
- Agent strip 与 picker 使用同一 stable order 和 `ThreadId`。
- 可见 agent 可单击切换，并有键盘等价路径。
- Narrow layout 不产生不可见但可点击区域。
- Modal、popup、strip、composer 与 transcript 无 click-through。
- Text selection、copy 和 link activation 遵循安全规则。
- Overlay 嵌套、外部程序、退出和 panic 正确恢复终端。
- 返回 inline 后 transcript 不丢失、不重复。
- 配置、状态、渲染、hit map、行为和生命周期有自动化覆盖。
