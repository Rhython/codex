# TUI 全屏交互实现状态

## 1. 说明

本文只记录 `doc/local/tui-fullscreen-design.md` 对应功能的实现进度、验证结果和待办项。目标架构、交互语义和验收标准以设计文档为准。

分支：`feature/tui-fullscreen`

相关提交：

- `08b3de3d4 feat(tui): add fullscreen rendering mode`
- `3bb108040 fix(tui): show render mode arguments`

## 2. 总体状态

| 领域 | 状态 | 说明 |
| --- | --- | --- |
| Inline/fullscreen 配置 | 已完成 | `TuiRenderMode`、默认值和 schema 已接入。 |
| `/tui` 模式切换 | 已完成 | 支持查询、fullscreen、inline 和持久化。 |
| Slash 参数签名 | 已完成 | 命令列表显示 `[inline|fullscreen]`。 |
| Slash 参数候选 popup | 未实现 | 输入 `/tui ` 后尚无独立候选列表。 |
| Fullscreen 固定底部布局 | 已完成 | Transcript 可滚动，composer/status 固定。 |
| 键盘历史滚动 | 已完成 | PageUp/PageDown、Ctrl+Home/Ctrl+End。 |
| 新内容计数 | 已完成 | Pinned viewport 显示 unseen rows 提示。 |
| 鼠标事件传递 | 已完成 | `Event::Mouse` 转为 `TuiEvent::Mouse`。 |
| Mouse capture 生命周期 | 已完成 | Fullscreen 启停、退出和外部程序恢复已接入。 |
| 鼠标滚轮 | 已完成 | 主 transcript 和 pager overlay 支持滚轮。 |
| 通用 hit map | 未实现 | 尚未建立每帧可点击区域表。 |
| Press/release/drag 状态机 | 未实现 | 离散点击和拖动尚未识别。 |
| Agent strip | 未实现 | 底部工作中 subagent 列表尚未渲染。 |
| 鼠标点击切换 agent | 未实现 | 需要复用 `SelectAgentThread(ThreadId)`。 |
| Agent strip overflow | 未实现 | `+N` 和紧凑布局尚未实现。 |
| Scrollbar 点击/拖动 | 未实现 | 只有键盘和滚轮滚动。 |
| Composer 鼠标定位/选择 | 未实现 | Mouse button/drag 事件被忽略。 |
| Transcript 文本选择/复制 | 未实现 | 仍依赖终端绕过 mouse capture 的选择能力。 |
| 链接鼠标激活 | 未实现 | 没有 link hit region。 |
| Popup/list 鼠标操作 | 未实现 | Popup 仍使用键盘操作。 |
| Transcript 虚拟化 | 未实现 | 每帧物化完整渲染行。 |

## 3. 已完成内容

### 3.1 配置与命令

- 新增 `TuiRenderMode::{Inline, Fullscreen}`。
- `[tui].render_mode` 默认 `inline`。
- `ConfigToml`、运行时 `Config` 和生成 schema 已同步。
- `/tui` 显示当前模式。
- `/tui fullscreen` 与 `/tui inline` 通过配置写入 API 持久化。
- 高优先级配置覆盖会阻止运行时切换并显示错误。
- `--no-alt-screen` 和 `tui.alternate_screen = "never"` 会否决 fullscreen。
- Slash command 弹层显示 `/tui [inline|fullscreen]`。

### 3.2 Fullscreen 渲染

- 主渲染代码位于 `codex-rs/tui/src/app/fullscreen.rs`。
- 上部 transcript 从 `transcript_cells` 和 active cell 渲染。
- Bottom pane 作为固定 renderable 放置在屏幕底部。
- Transcript viewport 根据 bottom pane 实际高度动态计算。
- 支持 follow bottom、pinned viewport 和 unseen rows。
- Raw/rich 模式切换、backtrack、clear 和 resize 避免污染 native scrollback。
- 返回 inline 时从 transcript 源重建终端 scrollback。

### 3.3 终端生命周期

- Alternate screen 使用 `alt_screen_depth` 引用计数。
- Main fullscreen 与 transcript/diff/approval overlay 可嵌套。
- Mouse capture 由显式状态管理，setter 幂等。
- 外部编辑器运行前临时恢复终端，返回后恢复 depth 和 capture。
- 正常退出和 panic hook 执行 best-effort 恢复。

### 3.4 鼠标基建

- `TuiEvent` 已包含 `Mouse(MouseEvent)`。
- Crossterm mouse event 已进入共享 event stream。
- 启动界面和 picker 的事件 match 已适配 Mouse variant。
- Fullscreen 主 transcript 的滚轮每次移动 3 行。
- Pager overlay 的滚轮每次移动 3 行。
- Mouse button、move 和 drag 事件尚未消费。

## 4. 可复用的既有 Agent 能力

- `AgentNavigationState` 保存 thread metadata 和 first-seen spawn order。
- `AgentPickerThreadEntry` 包含 nickname、role、agent path、running 和 closed。
- `current_displayed_thread_id()` 表示屏幕实际展示的 thread。
- `active_agent_label()` 为 footer 提供 displayed agent 标签。
- `Alt+Left/Right` 按 stable order 切换。
- `/subagents` picker 展示完整 agent 列表。
- `AppEvent::SelectAgentThread(ThreadId)` 是统一选择入口。
- `select_agent_thread_and_discard_side` 处理 thread 切换与 side conversation。

Agent strip 不应复制这些状态或另建排序规则。

## 5. 待实现工作

### 5.1 Agent strip

- 新建独立 agent-strip 展示模块。
- 从 agent navigation 和 attention state 构造纯 `AgentStripModel`。
- 定义各 liveness/attention 样式。
- 实现 Main、running、attention、displayed 候选规则。
- 实现 stable order、响应式标签、`+N` 和极窄布局。
- 将 strip 插入 fullscreen bottom surface。
- 增加宽屏、窄屏、Unicode、overflow 和状态快照。

### 5.2 Mouse hit map

- 定义 frame-scoped `MouseHitMap`、interaction layer 和 `MouseAction`。
- 让渲染器输出绝对 Rect，不在事件路径重算布局。
- 处理 stale frame、resize 和 overlay layer change。
- 建立 press/release 配对和 drag threshold。
- 增加 hover target 合并与重绘节流。

### 5.3 点击切换 Agent

- 为可见 agent 注册 `SelectAgentThread(ThreadId)`。
- 为 `+N` 注册 `OpenAgentPicker`。
- Displayed item 点击保持幂等。
- 复用 `AppEvent::SelectAgentThread`。
- 增加 in-flight switch 与最后目标合并。
- 切换后重置 viewport、unseen rows 和 selection。
- 覆盖失效 thread、closed race、side 和 parent-owned 测试。

### 5.4 其他鼠标操作

- 点击 unseen rows 提示恢复 follow bottom。
- Transcript scrollbar 轨道点击与 thumb 拖动。
- Popup/list 行 hover、点击和滚轮。
- Composer 光标定位、word/line 选择和拖动选择。
- Transcript 跨 cell 语义选择与边缘自动滚动。
- Selection copy 与既有 copy picker 协调。
- Link hit region 和安全修饰键激活。

### 5.5 性能

- 对长 transcript 做 profiling。
- 按 cell、width、render mode 和 revision 缓存 wrapped rows。
- 构建 cell 高度索引并只物化 viewport 附近行。
- 保证 hit regions 只与可见交互元素成正比。

## 6. 验证记录

### 6.1 构建

已执行：

```text
cargo build --bin codex
```

产物为 `codex-rs/target/debug/codex.exe`。

### 6.2 定向测试

以下测试已通过：

- Fullscreen viewport 键盘和鼠标滚动。
- Pinned viewport 新内容计数。
- Fullscreen 主界面快照。
- Mouse event forwarding。
- Alternate-screen 嵌套 owner 与 capture 生命周期。
- Pager overlay 鼠标滚轮。
- Fullscreen 配置解析和默认值。
- `/tui` slash command 分发。
- `/tui [inline|fullscreen]` 参数签名快照。

### 6.3 TUI crate 测试

最近一次 `just test -p codex-tui`：

- 3758 个测试执行。
- 3745 个通过。
- 13 个失败。
- 10 个跳过。

失败项来自既有 Windows 测试环境：缺少可解析 home directory、终端配色快照差异和 socket 地址测试。相关定向测试通过，未接受无关 snapshot 更新。

### 6.4 交互验收

使用 `RUST_LOG=trace` 和独立 log directory 验证：

- Fullscreen 启动且 composer 固定。
- PageUp 滚动不移动 composer。
- Pinned 状态收到新内容后显示 unseen rows。
- Ctrl+End 恢复 follow bottom。
- `/tui` 显示 `[inline|fullscreen]`。
- `/exit` 恢复 screen、cursor 和 terminal mode。
- Trace 日志未发现 fullscreen、mouse 或 alternate-screen panic。

## 7. 已知风险

- 每帧物化完整 transcript，长会话可能增加 CPU 和临时内存。
- Mouse capture 会改变终端原生文本选择；应用内选择尚未提供。
- Unseen rows 提示覆盖 transcript 最后一行。
- Viewport 使用渲染行号，resize 后不是语义 cell anchor。
- Fullscreen 滚动快捷键尚未纳入可配置 keymap。
- 点击和 drag 接入后需要扩大终端兼容测试矩阵。
