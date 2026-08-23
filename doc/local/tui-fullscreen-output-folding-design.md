# Fullscreen 输出块折叠设计

## 1. 文档目的

本文定义 Codex TUI 在 `tui.render_mode = "fullscreen"` 时的输出块折叠交互。目标是将命令、工具、MCP、搜索、Hook 和 subagent 活动从连续日志压缩为可扫描的摘要卡片，同时保留按需展开、全文搜索、复制、导出和错误诊断能力。

本设计是 `doc/local/tui-fullscreen-design.md` 的专项补充。主 fullscreen 文档负责 viewport、mouse hit map、增量渲染和 terminal lifecycle；本文负责 output block 的身份、摘要、折叠状态和交互语义。

## 2. 当前问题

当前 transcript 已对部分完成的 exec group 做摘要，但以下内容仍容易形成大面积视觉噪声：

- 正在运行或失败的长命令会展示多行参数和输出。
- 连续 `rg`、文件读取、测试和诊断命令各自占据多行。
- Tool invocation 与 result 可能表现为相邻但独立的历史内容。
- `Waiting for agents`、`Finished waiting` 和结果详情分散成多个块。
- 用户只能进入完整 transcript 查看更多内容，不能在当前位置展开单个块。
- Pinned viewport 中某个块结束或重新排版时可能改变历史高度。

希望得到的默认阅读层级是：用户消息和 assistant 结论最醒目；工具活动保留一行可辨识摘要；失败和进行中状态可见；详细参数和输出按需展开。

## 3. 设计目标

- Fullscreen normal view 中，所有符合条件的 tool/activity output 都有稳定 block identity。
- Tool call 与对应 result 属于同一个可折叠 block，不能分别展开。
- 完成成功的长 block 默认折叠为一行摘要。
- Running 与 failed block 保留有界 preview，不隐藏状态和关键错误。
- 只有确实存在隐藏内容的 block 才显示 disclosure indicator并注册点击区域。
- 鼠标和键盘都能定位、展开、折叠单个 block。
- 折叠状态不改变 rollout、模型上下文、服务端事件或 inline 渲染。
- Search、copy、export 和 native scrollback 对隐藏内容有明确且一致的语义。
- 展开/折叠后 viewport 使用语义 anchor，不因 block 高度变化跳屏。
- Collapsed block 不物化完整 body，长会话的 render 成本与可见内容相关。

## 4. 非目标

- 不在 inline 主界面增加 mouse capture 或折叠状态。
- 不修改 tool execution、event grouping 或 rollout 持久化格式。
- 不折叠 user prompt、assistant message、plan、approval、request-user-input 或重要系统警告。
- 不用折叠隐藏失败、权限请求或用户必须处理的动作。
- 不保证显示已被上游存储层永久截断的输出。
- 首期不提供按 tool kind 配置不同折叠阈值的复杂规则。

## 5. 术语

| 术语 | 定义 |
| --- | --- |
| output block | 一次 tool/activity invocation 及其进度、result 和完成 metadata 的统一 UI 单元。 |
| block header | 始终可见的一行状态、摘要和 disclosure indicator。 |
| block body | 命令参数、完整输出、diff、result payload 或活动详情。 |
| collapsed projection | Header 加可选的有界 running/error preview。 |
| expanded projection | Header 加当前本地仍可获得的完整 body。 |
| auto state | 根据 lifecycle 和默认密度自动选择的展示状态。 |
| manual intent | 用户显式展开或折叠后、优先于 lifecycle 自动转换的状态。 |

## 6. 哪些内容属于可折叠 block

### 6.1 首期包含

| Cell/活动类型 | Block identity 来源 | Collapsed 摘要 |
| --- | --- | --- |
| `ExecCell` / unified exec | 第一个稳定 `call_id`；后续 grouped calls 加入同一 block | Ran/Running N commands、成功/失败数、总输出行数、耗时。 |
| MCP tool call | MCP `call_id` | Tool display name、结果状态、payload 行数或 item 数。 |
| Web search | Search call/item id | Query、结果数、失败状态。 |
| File read/list/search activity | Tool call id | Read N files、Listed path、Found N matches。 |
| Patch/edit output | Tool call/item id | Updated N files、`+A -D`、失败状态。 |
| Hook output | Hook run id | Ran hook name、状态、输出行数、耗时。 |
| Subagent spawn/send/wait result | Collaboration tool call id | Started/Waited for N agents、完成/运行/失败数。 |
| Other structured tool result | Response item/call id | Sanitized tool name、状态、结果规模。 |

### 6.2 不包含

- `UserHistoryCell`。
- `AgentMessageCell`、`AgentMarkdownCell` 和 final response separator。
- Plan proposal/update。
- Approval、request-user-input、MCP elicitation 等交互请求。
- Session header、rate-limit、安全、更新、deprecation 和配置警告。
- 无稳定业务 identity 的任意 `PlainHistoryCell`。

“每个输出块”指每个结构化 tool/activity block，而不是机械地让所有 `HistoryCell` 都可折叠。为了折叠临时把普通文本按相邻位置分组是禁止的；缺少 identity 的活动必须先迁移为 typed cell。

## 7. 默认视觉设计

### 7.1 Collapsed success

```text
● ▸ Ran 5 commands · 5 succeeded · 143 lines · 1.8s
● ▸ Read 6 files
● ▸ Updated 3 files · +84 -12
● ▸ Waited for 3 agents · 2 completed · 1 still running
```

成功使用状态符号和样式，不只依赖绿色。摘要优先回答“做了什么、规模多大、结果如何”，不重复完整命令行。

### 7.2 Running compact preview

```text
◉ ▸ Running command · rg -n "MouseEvent" codex-rs/tui · 4s
    latest output line
```

Running block 在 auto state 下显示 header 和最多两行最新 preview。Preview 随 streaming 更新，但 block header 位置和 identity 不变。Reduced motion 下使用静态符号。

### 7.3 Non-zero/failed compact preview

```text
× ▸ Exited 1 · 18 lines · 620ms
    error: unresolved import `MouseHitMap`
    … +16 lines
```

Non-zero/failed auto state 显示最多三行 diagnostic tail；用户不展开也能看到关键诊断。Exec header 如实显示 exit code，不擅自把 `rg` exit 1 等状态解释成产品错误。需要 approval 或输入的活动不折叠为普通 failure，而由 modal/attention UI 接管。

### 7.4 Expanded

```text
● ▾ Ran 1 command · 37 lines · 410ms
  │ rg -n "MouseEvent" codex-rs/tui/src
  └ codex-rs/tui/src/app.rs:778: TuiEvent::Mouse(...)
    codex-rs/tui/src/tui.rs:568: Mouse(MouseEvent),
    ...
```

Header 在 expanded 状态仍保留，body 置于其下。Invocation 与 result 一起展开；再次触发 header toggle 回到 collapsed projection。

### 7.5 Indicator 与 hit target

- `▸` 表示仍有隐藏内容；`▾` 表示 body 已展开。
- 没有隐藏 body 时不显示 indicator，header 不可点击。
- Indicator、header 文本和 header 行剩余空白共同组成 toggle target；header 内独立 URL/file link 优先。
- Fullscreen block header 不再重复显示 `ctrl + t to view transcript`；详细 transcript 的全局提示只出现在 footer/help，inline 文案保持不变。
- Hover 只改变 header 样式并显示无副作用提示。
- Pressed 样式从 mouse down 保持到匹配的 release；拖动超过阈值后转换为文本选择，不触发 toggle。
- 极窄终端按“状态 + 动作 + 结果”保留信息，依次去掉耗时、行数和参数 preview，禁止 header 换成多行。

### 7.6 Fullscreen 密度与间距

折叠 block 仍沿用当前每个 `HistoryCell` 前插空行的策略，界面不会真正变紧凑，因此 fullscreen projection 单独定义 spacing：

- 相邻 collapsed/compact activity blocks 之间不插空行，形成连续的一行摘要列表。
- User/assistant message 与 activity block 之间保留一行语义分隔。
- Expanded block 与相邻 block 之间保留一行，body 内部不额外插空行。
- 同一个 logical block 的 start/progress/result fragments 合并后只保留一个 header。
- Inline 继续使用当前 separator 规则，不能因 fullscreen density 改变 scrollback 文本。

## 8. Auto state 与用户意图

```rust
enum OutputBlockIntent {
    Auto,
    UserCollapsed,
    UserExpanded,
}

enum ResolvedBlockPresentation {
    Summary,
    RunningPreview,
    ErrorPreview,
    Expanded,
}
```

Auto resolution：

| Lifecycle | 内容规模 | 展示 |
| --- | --- | --- |
| Running | 存在 body | `RunningPreview`。 |
| Running | 无 body | Header only，无 indicator。 |
| Succeeded | Expanded body 不超过 header 后一行 | 直接展示，不注册 toggle。 |
| Succeeded | Expanded body 超过一行 | `Summary`。 |
| Failed | 存在 body | `ErrorPreview`。 |
| Cancelled/stopped | 存在 body | `ErrorPreview`，使用 stopped/cancelled 文案。 |

Agent 发起的 tool/activity 使用上述 auto policy。用户通过 shell shortcut 明确发起的 `UserShell` 命令保持现有偏保守行为：短输出默认 expanded，超过既有 logical-line budget 后才使用 compact projection；用户仍可手动折叠。

用户意图规则：

- `UserExpanded` 在 running → succeeded/failed 转换后仍保持 expanded。
- `UserCollapsed` 在 streaming 和完成后保持 collapsed projection。
- Toggle `Auto` block 后写入 manual intent；不是暂时修改 auto resolver。
- Thread 切换保存 manual intent；session resume 默认重新使用 `Auto`。
- 只存储非 `Auto` intent，按 thread 使用有界 LRU；默认最多 2048 个手动 block state，淘汰后回到 `Auto`。
- Block 从 transcript 删除、backtrack 到之前、thread clear 或业务 identity 失效时清理 state。

### 8.1 自动完成时避免打断阅读

- `FollowBottom` 时，running block 完成可以立即解析为 success summary/error preview并继续贴底。
- Pinned viewport 中，若正在 hover、selection 或 keyboard focus 的 block 完成，延迟 auto-collapse，直到交互离开。
- Pinned viewport 中其他 block 可以自动转换，但必须通过 block/cell semantic anchor 保持屏幕顶部内容。
- Manual intent 永远不因“离开底部”或“回到底部”改变。

### 8.2 配置入口

```toml
[tui]
fullscreen_output_blocks = "auto"
```

| 值 | 行为 |
| --- | --- |
| `auto` | 默认；按 running/success/failure 和 UserShell policy 解析。 |
| `collapsed` | 新 thread 的 `global_mode` 从 collapsed 开始；needs-attention modal 仍不可隐藏。 |
| `expanded` | 新 thread 的 `global_mode` 从 expanded 开始；需要 range virtualization 才开放。 |

配置只决定 thread 首次创建时的 global mode。运行期间的 per-block intent 是 session-local UI state，不写回 config、rollout 或模型上下文。

## 9. 稳定身份与 grouping

### 9.1 P0：保留协议身份的 transcript source

当前 `TranscriptCells = Vec<Arc<dyn HistoryCell>>` 无法支撑可靠折叠：hydration 会把 `ThreadItem.id` 投影丢失，pagination/consolidation 会插入或替换 `Arc`，同一 wait call 的 started/completed 又可能生成多个 cell。实现 folding 前必须把 source transcript 改为带身份的 envelope：

```rust
struct TranscriptEntry {
    entry_id: TranscriptEntryId,
    block_id: Option<OutputBlockId>,
    revision: u64,
    cell: Arc<dyn HistoryCell>,
}

enum TranscriptEntryId {
    Persisted {
        thread_id: ThreadId,
        item_id: String,
        fragment: TranscriptFragmentKind,
    },
    Local {
        thread_id: Option<ThreadId>,
        sequence: u64,
    },
}

type TranscriptEntries = Vec<TranscriptEntry>;
```

- Persisted/hydrated entries 必须在 `thread_items_to_transcript_*` 边界保留 `ThreadItem::id()`，不能先转成 bare cell 后再猜 identity。
- 一个 `ThreadItem` 产生多个 UI fragments 时使用稳定的 `TranscriptFragmentKind`，不能使用当前 vector index。
- Session header、local warning 等 synthetic cell 使用 thread/session-scoped monotonic sequence，但默认没有 `block_id`。
- Active cell 在 item-start 时取得 identity，转为 finalized entry 或 group consolidation 后保持相同 `entry_id/block_id`。
- Pagination prepend、resize、raw/rich 切换和 `Arc` replacement 不改变 identity。
- Inline renderer 顺序遍历 entries 并保持当前输出；fullscreen projector 才按 `block_id` 合并 lifecycle fragments。

### 9.2 Logical block identity

```rust
struct OutputBlockId {
    thread_id: ThreadId,
    kind: OutputBlockKind,
    item_id: String,
}

enum OutputBlockKind {
    Exec,
    Mcp,
    Search,
    Patch,
    Hook,
    Collaboration,
    Tool,
}
```

- `item_id` 来自协议事件中的 call/item/run id；不得使用显示下标、命令文本 hash、nickname 或 `Arc` 地址。
- Grouped exec 使用第一个 call id 作为 block id，后续 calls 记录为 members；group consolidation 不改变 id。
- Invocation 开始、stream delta、result 和 completion 更新同一个 block model。
- Fullscreen projector 用 identity upsert/group fragments：Collaboration 的“Waiting”“Finished waiting”和结果详情共享同一 call id，只渲染一个持续更新的 block。禁止按相邻位置猜测。
- 多个 block 交错执行时，logical block 保留首次出现位置；后续 result 更新原 block，不在当前位置追加第二个 fullscreen header。Inline 仍保留既有事件顺序。
- Resume/replay 必须从持久化事件重新得到相同 identity；manual intent 本身不要求跨进程恢复。
- 迟到的 delta 或 completion 只能更新匹配 identity，不能复活已经删除或 closed 的 block。

### 9.3 Fullscreen projection update

```rust
enum FullscreenContribution {
    Content {
        entry_id: TranscriptEntryId,
        spacing: FullscreenSpacing,
    },
    OutputBlock {
        block_id: OutputBlockId,
        update: OutputBlockUpdate,
        entry_id: TranscriptEntryId,
    },
}

enum OutputBlockUpdate {
    AppendMember,
    AppendDetail,
    ReplaceProgress,
    ReplaceLifecycle,
}
```

相同 `block_id` 不自动等价于“去重”。Typed cell/converter 必须声明 update 语义：exec group member 是 append，stream preview 是 replace progress，wait completion 是 replace lifecycle，result payload 是 append detail。这样既能把截图中的 wait begin/end 合成一块，也不会错误吞掉同 ID 下本应保留的详情。

Projection 顺序为 source transcript → contributions → logical content/output blocks → fold state/spacing → viewport layout/hit map。Inline、detailed transcript 和 export 直接使用 source/full projection，不经过 normal fullscreen folding。

## 10. HistoryCell 接口边界

折叠能力属于 typed history cell 与 `TranscriptEntry` envelope，不在 fullscreen renderer 中维护 cell-kind downcast 列表。Entry 提供 identity/grouping，cell 提供结构化 metadata 和 projection。建议为 `HistoryCell` 增加可选、只读的 fullscreen block contract：

```rust
struct FullscreenOutputBlockMeta {
    kind: OutputBlockKind,
    lifecycle: OutputBlockLifecycle,
    can_expand: bool,
    available_body_lines: usize,
    permanently_omitted_lines: usize,
}

trait HistoryCell {
    fn fullscreen_output_block(&self) -> Option<FullscreenOutputBlockMeta> {
        None
    }

    fn fullscreen_block_header(&self, width: u16) -> Line<'static>;

    fn fullscreen_block_body(
        &self,
        width: u16,
        range: Range<usize>,
    ) -> Vec<Line<'static>>;
}
```

实际 Rust API 可以把默认 header/body 放入辅助 trait 或 descriptor，以避免强迫非 block cell 实现无意义方法；新增 trait 必须说明实现者如何保证 stable identity、line count 和 range rendering。

关键约束：

- Collapsed render 只读取 metadata、header 和 bounded preview，不构造 full body。
- Expanded body 支持 range/viewport rendering，不能要求先分配整个超长 `Vec<Line>`。
- `can_expand/has_hidden_detail` 来自语义 metadata，不能每帧同时渲染 compact/full 两份 lines 再比较，也不能随 terminal width 偶然变化。
- `available_body_lines` 是应用当前确实能展开的行数。
- `permanently_omitted_lines` 表示上游或 storage cap 已丢弃的内容，单独显示 `N lines unavailable`，不能伪装成可展开的 `+N lines`。
- Inline 的 `display_lines*`、raw output 和 transcript export API 保持原语义，不读取 fullscreen intent。
- Header summary 对控制字符、ANSI、换行和超长参数做 sanitize 与 grapheme-safe truncate。
- `ExecCell::display_lines` 与 `transcript_lines` 已分别提供 compact/full 基础语义；实现应复用内容构造器，但把固定的 transcript hint 替换为 fullscreen disclosure，不复制 command/output 数据。

## 11. Fullscreen state

```rust
struct FullscreenOutputBlocksState {
    threads: LruCache<ThreadId, ThreadFoldState>,
}

struct ThreadFoldState {
    global_mode: GlobalFoldMode,
    manual_intents: LruCache<OutputBlockId, OutputBlockIntent>,
    focused_block: Option<OutputBlockId>,
    revision: u64,
}

enum GlobalFoldMode {
    Auto,
    Collapsed,
    Expanded,
}
```

该状态属于 App/fullscreen presentation，不属于 `HistoryCell`：

- 同一 cell 数据可同时被 inline、fullscreen、transcript review 和 export 以不同 projection 使用。
- Cell lifecycle 更新不会覆盖用户 intent。
- Collapse-all/expand-all 只更新 `global_mode`，不遍历 transcript 或为每个 block 写 override。
- `revision` 进入 fullscreen transcript layout cache key；toggle 必须使 block height cache 失效。
- State 按 `ThreadId` 隔离；显示 subagent 时不能复用 Main 的 block state。
- Frame hit action 只携带 `OutputBlockId`，不携带 header 文本或 cell index。

## 12. 键盘与鼠标交互

### 12.1 Mouse

```text
MouseAction::ToggleOutputBlock(OutputBlockId)
    ↓ release 命中同一 stable action
AppEvent::ToggleFullscreenOutputBlock(OutputBlockId)
    ↓
更新 intent → semantic reflow → schedule frame
```

- 普通单击 header toggle。
- 双击 body 仍选择 word；三击选择 line。
- 从 header 开始拖动超过 threshold 后进入 selection，不 toggle。
- Overlay/modal 出现时背后 block regions 不生成或不响应。
- Stale frame、resize、thread switch 或 block replacement 取消 press。

### 12.2 Keyboard

新增可配置 actions：

| Action | 建议默认 | 行为 |
| --- | --- | --- |
| `transcript.focus_previous_block` | `Alt+Up` | 聚焦前一个可折叠 block并滚入视野。 |
| `transcript.focus_next_block` | `Alt+Down` | 聚焦后一个可折叠 block并滚入视野。 |
| `transcript.toggle_focused_block` | `Alt+Enter` | Toggle focused block。 |
| `transcript.collapse_all_blocks` | 无默认 | 将当前 thread `global_mode` 设为 collapsed。 |
| `transcript.expand_all_blocks` | 无默认 | 将当前 thread `global_mode` 设为 expanded。 |

单块 focus/toggle 只作用于 normal fullscreen；`Ctrl+T` detailed transcript 始终完整展开，不维护第二套 fold focus。Footer/hint 显示 effective keymap，不硬编码组合键。`expand_all_blocks` 只有在 expanded body 已支持 viewport-bounded range rendering 后才可开放，否则保持无绑定且不出现在帮助中。

Focus 不是 composer focus：它只为 transcript block navigation 提供视觉边界。输入普通字符仍进入 composer；Esc 清除 block focus 后再执行既有 Esc 语义。Mouse hover 不自动改变 keyboard focus。

## 13. Viewport、resize 与 streaming

- Viewport anchor 使用 stable cell/block identity 加 block 内语义位置，不使用全局 rendered row。
- Toggle 当前 viewport 上方的 block 后，通过新旧高度差调整 scroll projection，屏幕顶部内容保持不动。
- Toggle 与 viewport 相交的 block 时，保持 header 可见；从 expanded 折叠时若 anchor 位于 body，anchor 投影到 header。
- `FollowBottom` 下 toggle 后继续贴底；Pinned 下不强制回底部。
- Resize 后重新计算 header truncate、preview wrap 和 body height，block identity 与 intent 不变。
- Streaming 只更新 matching block；collapsed running preview 使用最新 bounded tail。
- Streaming body 高度变化时，expanded block 正常 reflow；collapsed block 的最大 preview 高度固定，避免每个 delta 推动历史。
- Manual toggle、global mode 和 lifecycle completion 通过同一 layout invalidation API，不分别修改 row offset。

## 14. Transcript review、搜索、复制与导出

### 14.1 Transcript review

- `Ctrl+T` 打开的 detailed transcript 始终使用 full available projection，符合其“查看完整记录”的现有语义。
- Detailed transcript 不读取或修改 normal fullscreen 的 `global_mode/manual_intents`，也不显示单块 disclosure。
- 退出 review 后 normal view 恢复进入前的 fold state、focus 和 viewport。
- Inline 会话打开既有 transcript overlay 时行为不变；folding contract 只在 fullscreen normal view 生效。

### 14.2 Search

- 搜索索引始终包含 block 的 full available body，不只搜索当前 visible projection。
- Fullscreen normal view 发起 search 时先进入 detailed transcript，再定位 full projection 中的 match。
- `n/N` 在 detailed transcript 内移动，不改变 normal fullscreen manual intent。
- 关闭搜索恢复 detailed transcript 的搜索前 anchor；退出 transcript 再恢复 normal fullscreen viewport。
- Permanently omitted 内容不在本地搜索结果中，搜索 UI 必须能提示范围不完整。

### 14.3 Copy/export

- 鼠标 selection 复制当前屏幕可见文本，不悄悄加入隐藏 body。
- “Copy block” action 若后续提供，复制 full available body并明确提示 omitted lines。
- `/copy` 的既有 assistant-response 语义不受影响。
- Transcript export、editor export、临时 native scrollback 和 fullscreen → inline 重建忽略折叠状态，使用原有完整 transcript projection。
- Raw output mode 忽略 folding，显示其既有 copy-friendly projection；退出 raw mode 后恢复 intent。

## 15. 增量渲染与性能

- `OutputBlockId + width + render_mode + lifecycle_revision + intent_revision` 参与 block layout cache key。
- Collapsed header/preview cache 与 expanded body cache分开；collapsed frame 不生成 expanded body。
- Toggle 会改变 transcript layout，damage 至少覆盖 transcript surface；terminal cell diff 仍只提交最终变化 cells。
- Toggle 不是 terminal baseline 失效，不需要 full repaint。
- Height index 保存 block collapsed/expanded height，用前缀和定位可见 blocks。
- `expand_all_blocks` 只把 thread `global_mode` 改为 expanded；height index 和 body renderer 仍只物化 viewport + overscan，不一次构造所有 body lines。
- Running preview 只保留/渲染固定行数，mouse move 与 hover 不使 body cache 失效。
- Per-thread state、manual intent LRU 和 focus 都有硬上限，不随完整 transcript 无界增长。
- 指标记录 block count、collapsed/expanded visible count、body materialized rows、toggle reflow latency 和 cache hit；不得记录命令或输出正文。

## 16. 安全与可访问性

- 折叠只改变 UI，不改变 tool result、rollout、模型上下文或权限。
- Failure、approval 和 needs-attention 同时使用符号、文字和颜色。
- Summary 不执行或重新解释命令文本。
- URL/file hit regions 只在 expanded/preview 可见正文中注册；隐藏 body 不存在不可见 click target。
- Keyboard action 覆盖 mouse toggle，screen reader/inline 路径继续使用完整线性输出。
- Reduced motion 禁用 running animation，保留静态 running 状态。
- `expand_all` 只有在 range virtualization 可用后开放，对超大 transcript 仍不得一次物化完整内容；export 继续走分块/backpressure 路径。

## 17. 错误与边界情况

| 场景 | 行为 |
| --- | --- |
| Toggle 时 block 已删除 | 忽略 stale action，请求 redraw，不影响相邻 block。 |
| Invocation 有 result、但 identity 不匹配 | 保持两个 typed blocks并记录诊断，禁止按相邻位置合并。 |
| Full body 已被 storage 截断 | 展示 unavailable marker；indicator 只代表仍可获得的 hidden rows。 |
| Block 展开渲染失败 | 回到 collapsed header，显示非阻塞错误并保留 intent 以便重试。 |
| Resize/overlay 发生在 mouse press 中 | 取消 press，不触发 toggle。 |
| Backtrack/clear 删除 block | 清除对应 focus 和 manual intent。 |
| Thread 切换期间收到 completion | 更新目标 thread model；不覆盖当前 thread viewport 或 focus。 |
| Failed block 没有正文 | 显示不可点击 failure header。 |
| Header 本身超过宽度 | Grapheme-safe truncate；status 和 disclosure indicator 优先保留。 |

## 18. 模块职责

| 模块 | 职责 |
| --- | --- |
| `history_cell` / typed cells | Stable block metadata、summary inputs、bounded preview 和 ranged body projection。 |
| `exec_cell` | Exec group identity、command/result combined body、success/failure/line counts。 |
| `thread_transcript` / source entries | 在 hydration、pagination、live→final 和 consolidation 中保留 entry/block identity。 |
| `app/fullscreen_transcript_projection` | 将 source entries 按显式 update 语义组合为 logical blocks并应用 dense spacing。 |
| `app/fullscreen_output_blocks` | Global mode、intent LRU、auto resolver、focus 和纯 layout model。 |
| `app/fullscreen` | 将 block model 放入 transcript layout、维护 semantic anchor。 |
| `app/fullscreen_mouse` | Header hit region、press/release/drag 和 toggle action。 |
| `pager_overlay` / transcript review | 始终完整的 detailed projection、全文搜索和 anchor。 |
| `keymap` | Focus/toggle/collapse-all/expand-all actions与有效提示。 |
| transcript export | 始终使用 full projection，不读取 folding intent。 |

折叠逻辑不得继续扩大 `app.rs`、`chatwidget.rs` 或 `chat_composer.rs`。纯状态、resolver、layout 和 tests 放入独立模块。

## 19. 测试设计

### 19.1 纯状态

- Auto running/success/failure/cancelled resolution。
- User expanded/collapsed 跨 streaming 和 completion 保持。
- Global auto/collapsed/expanded 与 per-block manual override precedence。
- LRU 淘汰、thread 隔离、clear/backtrack cleanup。
- Grouped exec 增加 calls 后 block id 不变。
- Delayed completion 不复活删除的 block。

### 19.2 Cell contract

- Exec、MCP、search、patch、hook 和 collaboration descriptor 深度相等测试。
- `can_expand` 与实际 available body 一致。
- Invocation/result 共同进入一个 expanded projection。
- Omitted/unavailable 与 UI-hidden line count 不混淆。
- Summary sanitize、Unicode truncate、narrow width 和控制字符。
- Range body rendering 拼接后等于 full available projection。

### 19.3 Snapshot 与 hit map

- Wide、narrow、极窄下的 success/running/failure/cancelled。
- Collapsed、expanded、hover、pressed、keyboard focused 和 search match。
- Grouped commands、MCP JSON、diff、agent wait 与无 output。
- 截图中的命令组 + wait started/completed 序列在 fullscreen 形成紧凑列表，wait 只出现一个 logical block。
- 只有可展开 header 注册 `ToggleOutputBlock(OutputBlockId)`。
- Header link 优先、body selection、drag threshold 和 overlay no-click-through。
- UI 变化必须提交并接受 `insta` snapshots。

### 19.4 Viewport 与行为

- Toggle viewport 上方、内部和下方 block 均保持 semantic anchor。
- Follow bottom 与 pinned 行为。
- Resize、raw/rich、streaming、completion 和 tool group consolidation。
- Mouse toggle 与 keyboard toggle 发送同一 app action。
- Stale frame、stale identity、thread switch、clear 和 backtrack。
- Hydration、pagination prepend、active→final、Arc replacement 和 group consolidation 后 identity 不变。
- Search 从 folded normal view 进入 full detailed transcript，`n/N` 定位隐藏 match，退出后 normal intent/viewport 不变。
- Selection 只复制 visible projection；export/native scrollback 包含 full projection。

### 19.5 性能

- Collapsed long body 不调用 full-body renderer。
- 10K blocks 中 idle/streaming/toggle 只物化 viewport + overscan。
- Expand-all 不创建完整 transcript `Vec<Line>`。
- Toggle frame 与 full logical-frame reference buffer 相等。
- Incremental terminal output 与 forced full repaint 最终 screen 相等。

## 20. 验收标准

- Fullscreen 中完成成功的长 tool/activity block 默认显示单行摘要。
- Running 和 failed block 在不展开时仍展示状态与有界关键 preview。
- Invocation 与 result 同开同关。
- 只有存在可获得隐藏内容的 block 才显示 `▸/▾` 并可点击。
- Mouse header click 和 keyboard action 都能稳定 toggle 相同 `OutputBlockId`。
- 手动 intent 不被 streaming、completion、resize 或 agent 切换覆盖。
- Toggle 不跳屏，不强制 pinned viewport 回到底部。
- Collapsed block 不物化 full body；长 transcript memory/render 成本有硬上限。
- Hidden 内容可通过 full detailed transcript 搜索，search 不改变 normal fold state。
- Selection 复制可见文本，export/native scrollback 使用 full projection。
- Inline UI、rollout、模型上下文和服务端协议行为完全不变。
- Exec、MCP、search、patch、hook、collaboration 的关键状态都有 snapshot 和行为覆盖。

## 21. 建议实现阶段

1. 引入 `TranscriptEntry` identity envelope并贯通 hydration、pagination、active→final 和 consolidation；保持 inline snapshots 不变。
2. 引入 `OutputBlockId`、typed cell contract、auto/manual/global state resolver 和纯测试；先覆盖 `ExecCell`。
3. Fullscreen projector 接入 lifecycle grouping、collapsed/expanded projection、dense spacing、semantic height 和 snapshot。
4. 接入 hit map、mouse toggle、keyboard focus/toggle 和 per-thread bounded intent。
5. 扩展 MCP、search、patch、hook、collaboration typed blocks；按 identity 合并 wait/result。
6. 接入 full detailed transcript search/export、range virtualization 和性能测试。

每个阶段必须是可独立评审、可回退且保持 inline 行为不变的完整切片。

## 22. 参考行为

Claude Code fullscreen 官方文档明确：只有存在更多内容的 tool result 可点击；点击 collapsed result 展开，再次点击折叠；tool call 与 result 一起展开。Codex 采用这一核心语义，但 block taxonomy、默认 running/error preview、keyboard focus、搜索和 export 行为以本文为准。

- <https://code.claude.com/docs/en/fullscreen#use-the-mouse>
