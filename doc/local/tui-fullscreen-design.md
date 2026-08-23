# TUI 全屏模式设计

状态：已实现

适用分支：`feature/tui-fullscreen`

主要实现提交：

- `08b3de3d4 feat(tui): add fullscreen rendering mode`
- `3bb108040 fix(tui): show render mode arguments`

## 1. 背景

Codex TUI 原有的主会话界面采用 inline 渲染：历史内容写入终端原生 scrollback，当前活动单元和输入区占用终端底部的动态 viewport。这种模式便于使用终端自身的选择、复制和回滚能力，但也有几个限制：

- 输入区会随着输出增长而移动，无法始终固定在屏幕底部。
- 历史区与输入区由终端 scrollback 和应用 viewport 共同管理，应用难以提供一致的页级滚动体验。
- resize、流式输出、历史重排和 overlay 之间需要维护较复杂的 scrollback 同步逻辑。
- 鼠标滚轮通常由终端处理，应用无法稳定感知滚动意图和“是否继续跟随最新输出”。

全屏模式的目标是提供类似 Claude Code 的稳定会话布局：会话历史占据可滚动的上部区域，composer、状态行和提示区固定在底部，由应用完整管理 viewport 和滚动状态。

## 2. 目标

### 2.1 产品目标

- 提供 `inline` 和 `fullscreen` 两种主会话渲染模式。
- 保持 `inline` 为默认值，避免改变现有用户的终端 scrollback 行为。
- 全屏模式使用 alternate screen，固定底部 composer，并让历史区可独立滚动。
- 支持在运行时通过 `/tui` 查询和切换模式。
- 将模式选择持久化到配置，使后续启动沿用用户选择。
- 提供键盘和鼠标滚轮滚动，并明确表示离开底部后出现的新内容。
- 保证 transcript、diff、approval 等既有全屏 overlay 可以安全嵌套。
- 在退出、panic、外部编辑器切换等路径中可靠恢复终端状态。
- Linux、macOS 和 Windows 使用同一套状态模型。

### 2.2 工程目标

- 复用现有 `transcript_cells` 和 `HistoryCell` 渲染能力，不引入第二套会话数据模型。
- 将全屏主渲染集中在独立模块，避免继续扩张 `app.rs` 和 `chatwidget.rs`。
- 保持配置、命令、事件、终端生命周期和渲染状态之间的职责边界。
- 鼠标支持先建设通用事件基建，本阶段只消费滚轮事件。
- UI 变化必须有 `insta` 快照覆盖。

## 3. 非目标

本阶段不包含：

- 文本拖拽选择、应用内复制或自动复制。
- 鼠标点击定位光标、点击按钮、点击链接或拖动滚动条。
- 自定义滚动速度、平滑滚动或惯性滚动。
- 历史行虚拟化、增量布局缓存或超长会话性能重构。
- 替换 transcript/diff/approval 等现有 pager overlay。
- 改变模型上下文、rollout 格式或服务端协议。
- 将全屏模式设为默认模式。

## 4. 用户体验

### 4.1 配置

配置项位于 `[tui]`：

```toml
[tui]
render_mode = "fullscreen"
```

合法值：

| 值 | 行为 |
| --- | --- |
| `inline` | 默认值。主会话写入终端原生 scrollback。 |
| `fullscreen` | 主会话在 alternate screen 中全屏渲染。 |

全屏模式依赖 alternate screen。以下任一条件成立时，全屏不可用：

- 启动参数包含 `--no-alt-screen`。
- 配置为 `tui.alternate_screen = "never"`。

如果启动配置请求 fullscreen，但 alternate screen 被禁用，应用会回退到 inline，并显示启动警告。

### 4.2 Slash command

命令行为：

| 命令 | 行为 |
| --- | --- |
| `/tui` | 显示当前渲染模式和切换提示。 |
| `/tui fullscreen` | 持久化配置并切换到全屏模式。 |
| `/tui inline` | 持久化配置并切换到 inline 模式。 |

`/tui default` 作为兼容别名等价于 `/tui inline`，但不在主要用法提示中展示。

Slash command 弹层显示 `/tui [inline|fullscreen]`，使用户在提交命令前即可看到可选参数。未知参数返回：

```text
Usage: /tui [fullscreen|inline]
```

### 4.3 全屏布局

```text
┌──────────────────────────────────────────────┐
│ finalized transcript                         │
│                                              │
│ active response / command output             │
│                                              │
│ ↓ N new rows · Ctrl+End to follow            │  ← 仅离开底部后出现
├──────────────────────────────────────────────┤
│ composer / approval / active bottom view     │
│ status line and hints                        │
└──────────────────────────────────────────────┘
```

上部 transcript 使用屏幕扣除 bottom pane 后的全部高度。bottom pane 高度由现有 renderable 的 `desired_height` 决定，因此多行输入、状态提示和底部弹层仍可自然增高；transcript 自动让出空间。

### 4.4 滚动操作

仅当主会话没有 modal 或 popup 占用输入时，全屏历史滚动快捷键才会被消费。

| 输入 | 行为 |
| --- | --- |
| `PageUp` | 向上滚动一页。 |
| `PageDown` | 向下滚动一页；到达底部后恢复自动跟随。 |
| `Ctrl+Home` | 跳到历史顶部。 |
| `Ctrl+End` | 跳到历史底部并恢复自动跟随。 |
| 鼠标滚轮向上 | 向上滚动 3 行。 |
| 鼠标滚轮向下 | 向下滚动 3 行；到达底部后恢复自动跟随。 |

一页定义为 `viewport_height - 1`，最少为 1 行。保留一行重叠内容有助于用户在翻页后保持阅读定位。

### 4.5 新内容提示

当用户位于底部时，新增内容自动进入视口，保持实时跟随。

当用户主动向上滚动后：

- viewport 顶部保持不变，不被新内容推走。
- 新增的 transcript 行数累加到 `unseen_rows`。
- transcript 最后一行覆盖显示 `↓ N new rows · Ctrl+End to follow`。
- 回到底部后清零计数并恢复自动跟随。

## 5. 总体架构

### 5.1 组件关系

```text
crossterm EventStream
        │
        ├── Key / Paste / Resize / Focus
        └── Mouse
              │
              ▼
          TuiEvent
              │
              ▼
        App::handle_tui_event
              │
        ┌─────┴──────────────────┐
        │                        │
  overlay active          primary conversation
        │                        │
  overlay handler       fullscreen input handler
                                 │
                                 ▼
                         FullscreenState

transcript_cells ─┐
active cell ──────┼── App::render_fullscreen_chat_frame
bottom pane ──────┘              │
                                 ▼
                         alternate-screen frame
```

### 5.2 代码所有权

| 位置 | 职责 |
| --- | --- |
| `protocol/src/config_types.rs` | 定义跨 crate 的 `TuiRenderMode`。 |
| `config/src/types.rs` | 定义 `ConfigToml` 中 `[tui].render_mode`。 |
| `core/src/config/mod.rs` | 将配置解析为运行时 `Config::tui_render_mode`。 |
| `tui/src/app/fullscreen.rs` | 全屏状态、模式切换、输入处理和主会话渲染。 |
| `tui/src/app.rs` | 顶层事件分发和 inline/fullscreen 渲染路由。 |
| `tui/src/chatwidget/rendering.rs` | 提供可复用的固定 bottom pane renderable。 |
| `tui/src/tui.rs` | alternate screen、鼠标捕获和终端恢复生命周期。 |
| `tui/src/tui/event_stream.rs` | 将 crossterm 鼠标事件映射为 `TuiEvent::Mouse`。 |
| `tui/src/pager_overlay.rs` | 让既有 pager overlay 消费鼠标滚轮。 |
| `tui/src/chatwidget/slash_dispatch.rs` | 解析 `/tui` 参数并发送模式切换事件。 |

## 6. 状态模型

### 6.1 渲染模式

```rust
enum TuiRenderMode {
    Inline,
    Fullscreen,
}
```

`Inline` 是 serde、schema 和 Rust `Default` 的统一默认值。模式存放在运行时 `Config` 中，渲染路径通过 `App::fullscreen_enabled()` 查询，不在多个组件中维护重复布尔状态。

### 6.2 FullscreenState

全屏 viewport 的最小状态为：

| 字段 | 含义 |
| --- | --- |
| `scroll_top: Option<usize>` | `None` 表示跟随底部；`Some(row)` 表示固定到指定顶部行。 |
| `last_content_height` | 上一帧 transcript 总行数。 |
| `last_viewport_height` | 上一帧 transcript 可见高度。 |
| `unseen_rows` | 离开底部后累计新增的行数。 |

关键不变量：

1. `scroll_top == None` 时，实际顶部始终为 `content_height - viewport_height`。
2. `scroll_top == Some(top)` 时，`top` 每帧被夹到当前合法范围。
3. 任何回到底部的操作都调用 `follow_bottom()`，同时清零 `unseen_rows`。
4. 只有固定 viewport 且内容高度增长时才累计 `unseen_rows`。
5. 内容或 viewport 变短时使用饱和运算，避免下溢。

### 6.3 模式状态转换

```text
                   /tui fullscreen
 Inline ───────────────────────────────────▶ Fullscreen
   ▲                                              │
   │                                              │
   └──────────────────────────────────────────────┘
                    /tui inline
```

Inline → Fullscreen：

1. 验证 alternate screen 是否允许。
2. 通过 app-server config API 持久化 `tui.render_mode`。
3. 检查写入是否被更高优先级配置覆盖。
4. 更新内存配置并重置 `FullscreenState`。
5. 清空尚未写入的 inline history 行。
6. 进入 alternate screen。
7. 开启鼠标事件捕获。
8. 请求重绘并显示成功消息。

Fullscreen → Inline：

1. 持久化配置并检查覆盖状态。
2. 更新内存配置并重置 `FullscreenState`。
3. 关闭鼠标捕获。
4. 离开 alternate screen，恢复原 inline viewport。
5. 从源数据重新渲染 transcript，并一次性写回终端 scrollback。
6. 请求重绘并显示成功消息。

写配置发生在终端状态切换之前，避免只在当前进程生效。若写入返回 `OkOverridden`，配置虽然写入对应层，但运行时不切换，并告知用户存在高优先级覆盖。

## 7. 渲染设计

### 7.1 单一数据源

全屏模式不复制历史模型。每帧从以下既有源重新生成画面：

- `App::transcript_cells` 中已经完成的历史单元。
- `ChatWidget` 当前 active cell 的 transcript 行。
- `ChatWidget::fullscreen_bottom_renderable()` 返回的 bottom pane。

这保证 inline 和 fullscreen 共享相同的消息、命令、diff、markdown、raw/rich 和 hyperlink 语义。

### 7.2 每帧算法

`render_fullscreen_chat_content` 的顺序为：

1. 取完整屏幕宽度，并计算 history wrap width。
2. 按当前 `HistoryRenderMode` 渲染所有 finalized cells。
3. 在非 continuation cell 之间插入空行。
4. 追加 active cell 的可见 transcript 行。
5. 计算 bottom pane 的期望高度，并限制到屏幕高度。
6. 用 `screen_height - bottom_height` 得到 transcript viewport 高度。
7. 调用 `FullscreenState::update_layout` 计算合法 `scroll_top`。
8. 只选取可见 transcript 行。
9. 清空本帧 buffer，绘制 transcript、新内容提示和 bottom pane。
10. 将 cursor 位置和样式交回 bottom renderable 决定。

### 7.3 固定 bottom pane

`fullscreen_bottom_renderable()` 复用现有 bottom pane，并保留其 composer 右侧空间计算。它在顶部增加一行间距，将 transcript 与输入区视觉分隔。bottom pane 本身继续负责：

- composer 文本和光标。
- slash/file/skill 等输入弹层。
- approval 或其他 active bottom view。
- 状态行、快捷键提示和 transient feedback。

### 7.4 Resize

全屏模式不重写终端 scrollback，因此 resize 只需在下一帧：

- 使用新宽度重新包装 transcript 行。
- 使用新高度重新计算 bottom pane 和 transcript viewport。
- 将固定的 `scroll_top` 夹到新范围。
- 跟随底部状态继续对齐最新内容。

既有 inline resize-reflow 路径在 fullscreen 下被跳过或只清理内部流状态，避免同一份历史同时由 source renderer 和终端 scrollback 拥有。

## 8. 历史与 scrollback 协调

### 8.1 Fullscreen 期间

新 history cell 仍加入 `transcript_cells`，但不写入终端原生 scrollback。相关入口在发现 fullscreen 后只请求下一帧。这样可以避免：

- alternate screen 内发生不可见的原生 scrollback 写入。
- 切换模式后出现重复历史。
- resize/reflow 使用旧宽度污染 scrollback。

initial replay buffer、stream finish reflow、backtrack rebuild 和 raw output reflow 等 inline 专用路径也在 fullscreen 下短路或转换为 source-backed redraw。

### 8.2 返回 Inline

离开 fullscreen 时，应用根据当前终端宽度重新生成完整 transcript，再通过现有 history insertion API 写回 scrollback。用户不会得到 fullscreen 内部的 viewport 偏移，但会得到一份按当前宽度包装、可由终端继续滚动的会话历史。

### 8.3 Clear、backtrack 和 raw mode

- `/clear` 清掉 pending history，并在 alternate screen 中只清当前可见屏幕；需要显示的新 header 进入 `transcript_cells`。
- backtrack 完成后重置 fullscreen viewport，不执行 inline scrollback rebuild。
- raw/rich 输出模式切换后重置 fullscreen viewport并重绘；inline 模式继续走即时 reflow。

## 9. Alternate screen 生命周期

### 9.1 引用计数

`Tui` 使用 `alt_screen_depth` 管理 alternate screen，而不是单一布尔值：

- 第一个 owner 从 0 增加到 1 时，保存 inline viewport、进入 alternate screen 并扩展到终端全尺寸。
- 后续 owner 只增加深度。
- owner 释放时减少深度。
- 只有深度回到 0 时，才真正离开 alternate screen并恢复保存的 viewport。

这解决了主 fullscreen 与 transcript/diff/approval overlay 的嵌套问题：主界面持有第一层，overlay 可临时持有第二层；overlay 关闭后仍留在 fullscreen，而不会错误返回 inline buffer。

### 9.2 Mouse capture

鼠标捕获是独立状态 `mouse_capture_active`，并具有幂等 setter：

- 进入主 fullscreen 后启用 `EnableMouseCapture`。
- 离开最后一层 alternate screen 时确保禁用。
- overlay 嵌套本身不重复启停捕获。
- 只有主 fullscreen 需要常驻鼠标捕获。

### 9.3 外部程序

调用外部编辑器等交互程序时，`with_restored`：

1. 暂停 TUI event stream，避免争抢 stdin。
2. 保存 alternate screen 深度和鼠标捕获状态。
3. 临时离开 alternate screen并恢复终端模式。
4. 运行外部程序。
5. 重新设置 TUI 模式，恢复原深度和鼠标捕获。
6. 清理缓冲输入、恢复事件流并触发尺寸复查。

### 9.4 退出和 panic

正常退出、restore guard 和 panic hook 都执行 best-effort 终端恢复。恢复顺序保证鼠标报告关闭、alternate screen 退出、光标和终端模式恢复，避免 shell 留在无光标或持续上报鼠标事件的状态。

## 10. 鼠标事件基建

### 10.1 事件模型

`TuiEvent` 新增：

```rust
Mouse(MouseEvent)
```

`TuiEventStream` 将 crossterm 的 `Event::Mouse` 原样映射到该事件。各启动界面、picker 和 app 顶层 match 显式处理或忽略 Mouse，保持 exhaustive match，避免以后新增事件时被 wildcard 静默吞掉。

### 10.2 路由优先级

事件路由顺序：

1. 如果存在 app-level overlay，由 overlay 处理事件。
2. 否则，如果主界面处于 fullscreen 且没有 modal/popup，由 `FullscreenState` 处理滚轮。
3. 未消费的鼠标事件当前忽略。

Pager overlay 同样支持滚轮，每次移动 3 行。由 overlay 优先消费可避免滚轮同时移动 overlay 和背后的主会话。

### 10.3 当前边界

虽然基建传递完整 `MouseEvent`，本阶段只处理 `ScrollUp` 和 `ScrollDown`。按下、释放、拖动、移动和按键组合被安全忽略，为后续点击、选择或 hover 功能保留扩展空间。

## 11. 启动与配置协调

启动分两次协调终端状态：

1. 初始配置可用后，如果请求 fullscreen 且允许 alternate screen，尽早进入 alternate screen并开启鼠标捕获，避免 bootstrap 期间先污染普通 scrollback。
2. 完整配置和启动选择完成后，再根据最终配置校准。如果最终不是 fullscreen，退出初始 alternate screen；如果 fullscreen 被 CLI 或配置禁止，则回退 inline并写入启动警告。

`tui.alternate_screen` 控制“是否允许使用 alternate screen”，`tui.render_mode` 控制“主会话如何渲染”。两者职责不同：overlay 仍可能使用 alternate screen，而 fullscreen 主会话必须同时满足两项条件。

## 12. 错误处理

| 失败点 | 行为 |
| --- | --- |
| 配置写入失败 | 保持当前模式，显示错误。 |
| 配置被高优先级层覆盖 | 不切换运行时模式，解释覆盖原因。 |
| fullscreen 被禁用 | 保持 inline，显示明确的 CLI/配置提示。 |
| 进入 alternate screen 失败 | 回滚内存模式为 inline并显示错误。 |
| 启用 mouse capture 失败 | 尝试离开 alternate screen，回滚为 inline并显示错误。 |
| 离开 fullscreen 失败 | 报错并依赖最终 restore guard 做 best-effort 清理。 |
| panic | panic hook 先恢复终端，再调用原 panic hook。 |

所有尺寸和行数运算使用饱和或夹取逻辑，避免极小终端、零高度 viewport 或内容缩短导致整数下溢。

## 13. 兼容性

### 13.1 配置兼容

- 新字段有默认值，旧配置无需迁移。
- 默认 `inline` 保持原行为。
- 配置 schema 已同步生成。
- 未新增破坏性的 CLI 参数或 app-server API。

### 13.2 终端兼容

- 终端控制统一通过 crossterm。
- alternate screen 被显式禁用时不会强制开启。
- mouse capture 只在需要时开启，减少对终端文本选择的影响。
- 退出和外部程序切换路径恢复原终端状态。

### 13.3 功能兼容

- modal/popup 打开时主会话滚动快捷键不抢占输入。
- app-level overlay 继续拥有自己的全屏渲染和滚动逻辑。
- agents dashboard 等已有全屏视图优先于主会话 fullscreen renderer。
- side conversation、task running 和 bare command 场景仍可使用 `/tui`。

## 14. 性能特征

当前实现每帧重新遍历 `transcript_cells`、按当前宽度生成所有 transcript 行，再截取可见窗口：

- 时间复杂度约为 `O(total_rendered_rows)`。
- 临时内存约为 `O(total_rendered_rows)`。
- 优点是实现简单、状态一致、resize 正确，并直接复用现有 `HistoryCell`。
- 风险是超长会话在频繁流式重绘时成本会上升。

本阶段接受该成本，因为目标是先建立正确的渲染和输入模型。后续若 profiling 证明必要，可引入按 cell 高度索引、wrap cache 和可见区虚拟化，但必须保持 `transcript_cells` 为语义数据源，并正确处理宽度、render mode 和 active cell revision 的失效。

## 15. 测试策略

### 15.1 单元与状态测试

`app/fullscreen_tests.rs` 覆盖：

- PageUp/PageDown 与鼠标滚轮对固定 viewport 的影响。
- 到达底部后恢复 follow 状态。
- 固定 viewport 时新增行不移动顶部，并累计 unseen rows。
- fullscreen 主界面布局和新内容提示快照。

### 15.2 终端生命周期测试

覆盖：

- crossterm Mouse 事件转发为 `TuiEvent::Mouse`。
- alternate screen 多 owner 嵌套，只有最后一个 owner 离开时才恢复。
- mouse capture 与嵌套 alternate screen 的生命周期。
- pager overlay 鼠标滚轮更新 scroll offset。
- resize 事件与缓存 screen size 协调。

### 15.3 配置与命令测试

覆盖：

- `render_mode = "fullscreen"` 的配置反序列化和运行时映射。
- 未配置时默认 inline。
- `/tui`、`/tui fullscreen` 和 `/tui inline` 的事件分发。
- slash command 弹层中的 `[inline|fullscreen]` 参数提示快照。

### 15.4 交互验收

按 `test-tui` 约定使用：

```powershell
$env:RUST_LOG = "trace"
just codex -c 'tui.render_mode="fullscreen"' -c 'log_dir="<temp-log-dir>"'
```

手工检查：

1. 启动直接进入 fullscreen，composer 固定在底部。
2. 输入 `/tui` 能看到 `[inline|fullscreen]` 参数提示。
3. 生成超过一屏的历史。
4. PageUp 后 composer 位置不变。
5. viewport 固定时新增输出出现 unseen rows 提示。
6. Ctrl+End 恢复自动跟随。
7. 鼠标滚轮可以滚动主历史和 pager overlay。
8. `/tui inline` 能恢复终端 scrollback。
9. `/exit` 后光标、raw mode、mouse capture 和原 screen buffer 正常恢复。
10. trace 日志无 panic 或 terminal lifecycle 错误。

## 16. 已考虑的替代方案

### 16.1 继续扩展 inline viewport

方案：保留普通 screen，只通过移动 terminal viewport 模拟固定 composer。

未采用原因：终端 scrollback、应用 viewport 和 resize reflow 仍然是多个所有者，鼠标滚动也主要由终端消费，难以建立稳定的 follow/unseen 状态。

### 16.2 把主会话实现成现有 pager overlay

方案：长期打开 transcript pager，并在底部叠加 composer。

未采用原因：pager 的生命周期和输入模型面向临时只读视图，不适合作为持续变化、可输入、带 active cell 的主界面。

### 16.3 全屏作为默认值

未采用原因：这会改变终端 scrollback、文本选择和现有自动化行为。先以 opt-in 配置发布更安全，也便于收集终端兼容性反馈。

### 16.4 启动后才进入 alternate screen

未采用原因：bootstrap 输出可能先写入普通 scrollback，造成闪烁和切换前后的重复视觉内容。当前设计在初始配置确认后尽早进入，并在完整配置加载后再校准。

## 17. 已知限制与后续工作

### 17.1 已知限制

- mouse capture 开启时，终端原生拖拽选择可能需要终端的修饰键绕过；应用尚未提供自己的选择复制。
- 新内容提示覆盖 transcript viewport 的最后一行，而不是额外占用布局高度。
- viewport 使用渲染后的行号定位；终端宽度变化后保持的是近似行位置，不是语义 cell 锚点。
- 每帧物化完整 transcript，超长会话可能产生性能压力。
- 滚动快捷键目前固定，不属于可配置 keymap。
- slash command 显示参数签名，但输入参数后的候选值尚不是独立可选择 popup。

### 17.2 可选后续阶段

1. 引入 cell 高度索引和可见区域虚拟化。
2. 使用 `(cell_id, intra_cell_row)` 保存语义滚动锚点，提高 resize 稳定性。
3. 将 fullscreen 滚动动作纳入 RuntimeKeymap。
4. 增加可视滚动条、百分比或当前位置指示。
5. 为 `/tui ` 增加真正的参数候选 popup 和 Tab 补全。
6. 评估应用内文本选择、复制和链接点击。
7. 根据终端能力探测决定是否启用 mouse capture 或提供显式关闭选项。

## 18. 验收标准

功能完成需要同时满足：

- 默认启动行为与原 inline 模式一致。
- 配置和 `/tui` 均可进入、退出 fullscreen。
- 禁用 alternate screen 时不会进入 fullscreen。
- composer 在内容增长和历史滚动时保持固定。
- 键盘和鼠标滚动边界正确，无整数下溢或越界。
- 离开底部后新内容不会移动当前 viewport，并显示准确计数。
- overlay 嵌套不会提前退出 alternate screen。
- 切回 inline 后历史重新进入终端 scrollback，且不重复。
- 外部程序、正常退出和 panic 恢复终端状态。
- 配置、事件、渲染、鼠标、生命周期和 UI 快照测试具备覆盖。
- Linux、macOS 和 Windows 均能编译。

## 19. 关键决策摘要

| 决策 | 结论 |
| --- | --- |
| 默认模式 | `inline`。 |
| 全屏承载 | alternate screen。 |
| 历史数据源 | 复用 `transcript_cells` 和 active cell。 |
| 固定区域 | bottom pane 固定，transcript 使用剩余高度。 |
| 滚动状态 | `None = follow bottom`，`Some(top) = pinned`。 |
| 新内容策略 | pinned 时保持 viewport 并累计 unseen rows。 |
| 鼠标范围 | 建立通用事件基建，本阶段仅支持滚轮。 |
| overlay 协调 | alternate screen 引用计数。 |
| 配置切换 | 先持久化并检查覆盖，再切换终端状态。 |
| 返回 inline | 从源 transcript 重建原生 scrollback。 |
| 性能策略 | 当前优先正确性，后续按 profiling 做虚拟化。 |

