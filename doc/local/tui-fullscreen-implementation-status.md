# TUI 全屏交互实现状态

## 1. 说明

本文记录 `tui-fullscreen-design.md` 和 `tui-fullscreen-output-folding-design.md` 在当前共享工作树中的实现状态。目标语义仍以两份设计文档为准；本文只描述已经落地、已经验证和明确留到后续阶段的内容。

当前分支：`feature/tui-fullscreen`。

状态含义：

- **已完成**：首期路径已经接入，并有定向测试或快照覆盖。
- **已完成（首期）**：满足首期正确性要求，仍保留后续性能或交互增强空间。
- **部分完成**：主路径可用，但设计中的增强行为尚未全部落地。
- **二期**：设计已明确不要求首期实现。

## 2. 总体状态

| 领域 | 状态 | 当前实现 |
| --- | --- | --- |
| Inline/fullscreen 配置 | 已完成 | `render_mode`、mouse、repaint、auto-scroll、copy-on-select、scroll speed/acceleration 和 output-block mode 已接入运行时配置与 schema。 |
| `/tui` 模式切换 | 已完成 | 支持查询、持久化切换、首帧确认和失败回滚。 |
| `/tui ` 参数候选 | 已完成 | 提供 `inline`、`fullscreen`，支持方向键、Tab、Enter 和 fullscreen 鼠标点击。 |
| 固定 bottom surface | 已完成 | Transcript 独立滚动；agent strip、composer、active bottom view 和 footer 固定在底部。 |
| Stable transcript identity | 已完成 | Persisted/local entry ID 贯通 append、prepend、hydration 和 active cell；fullscreen、viewport 与搜索复用稳定身份。 |
| Semantic viewport | 已完成（首期） | 按 thread 保存 follow/pinned anchor、unseen item 和 viewport，高度变化与 folding reflow 后保持 item anchor。 |
| Viewport-lazy projection | 已完成（首期） | 使用高度缓存和 ranged body projection，只为可见范围物化正文；collapsed 大输出不请求 full body。 |
| Fullscreen output folding | 已完成 | Exec、MCP、search、patch、hook、collaboration 和 structured tool output 接入 typed block contract。 |
| Lifecycle grouping | 已完成 | 相同业务 identity 的 start/progress/result 在 fullscreen 更新同一 block；Patch failure 等完成状态保留真实 lifecycle。 |
| 增量 terminal commit | 已完成 | 完整 logical frame + 双 buffer cell diff；无变化帧可以零 cell 更新；full repaint 与失败恢复已接入。 |
| Agent strip | 已完成 | Stable order、状态、响应式压缩、`+N`、极窄摘要和 `ThreadId` 点击切换已接入。 |
| Mouse hit map | 已完成 | 每帧绝对坐标 regions、layer、stale-frame、press/release/drag、hover 和 mouse mode 已接入。 |
| Scrollbar / popup / composer click | 已完成 | Transcript 轨道与 thumb、popup 行与滚轮、composer grapheme-safe 光标定位已接入。 |
| Transcript selection / copy | 已完成（首期） | Drag selection、可见投影高亮、Ctrl+C 和 copy-on-select 已接入。 |
| 安全链接激活 | 已完成 | 只接受安全 http/https/file target，拒绝 UNC/network file URL，并要求平台修饰键。 |
| Transcript review / search | 已完成 | Full projection、`/`、`n/N`、匹配高亮、取消恢复 anchor 和 streaming revision 已接入。 |
| Prompt / native / editor review | 已完成 | 前后 prompt 跳转、`[` 临时 native scrollback、`v` 外部编辑器已接入 effective pager keymap。 |
| Startup health | 已完成 | Failed-start marker、稳定窗口、连续失败 inline 回退和显式 retry 已接入。 |
| Unified effective capabilities | 部分完成 | 非 TTY、`TERM=dumb`、tmux control mode、mouse/repaint fallback 已有基础判断；统一 capability 对象与完整查询仍待补。 |
| Damage-guided partial composition | 二期 | 首期故意完整构造可见 logical frame；尚未实现 `FrameDamage` surface 级跳绘。 |

## 3. 已完成内容

### 3.1 配置、入口与模式转换

- `[tui].render_mode` 默认仍为 `inline`；fullscreen 不会无条件成为默认值。
- 已接入：
  - `mouse_mode = "full" | "scroll" | "off"`。
  - `fullscreen_repaint = "auto" | "incremental" | "full"`。
  - `auto_scroll`、`copy_on_select`。
  - `scroll_speed`、`scroll_acceleration`。
  - `fullscreen_output_blocks = "auto" | "collapsed" | "expanded"`。
- `/tui` 查询显示当前 render、mouse、repaint 和 output-block mode。
- `/tui fullscreen` 与 `/tui inline` 通过配置写入 API 持久化；高优先级覆盖仍会阻止运行时切换并给出错误。
- `--no-alt-screen`、`tui.alternate_screen = "never"` 和已知不兼容 terminal 会否决 fullscreen。
- 进入 fullscreen 时，alternate screen、mouse capture 和首帧 presentation 任一步失败都会走补偿性回滚；成功提示只在首帧提交成功后产生。
- Slash popup 仍显示 `/tui [inline|fullscreen]`，输入 `/tui ` 后切换为稳定 ID 的参数候选列表。

### 3.2 Transcript source、viewport 与 lazy projection

- `App` 为 transcript cells 维护同序的 stable entry IDs：
  - Hydrated/persisted item 使用 thread + item + fragment identity。
  - Local/synthetic/active cell 使用 thread-scoped monotonic identity。
  - Prepend、append、active→final 和 replay 不再依赖 `Arc` 地址作为跨帧权威身份。
- Fullscreen viewport 按 displayed `ThreadId` 隔离；Main 与 subagent 往返时恢复各自 follow/pinned/unseen 状态。
- Pinned 状态累计语义 item 数；active streaming 增长至少显示一个 unseen item，回到底部后清零。
- Folding、resize、prepend 和 streaming reflow 使用 stable item/block anchor，而不是把全局 rendered row 当作长期状态。
- Projection 先计算 item/block 高度，再只物化与 viewport 相交的 lines；expanded block 通过 `body(range)` 请求局部正文，running/error preview 也只在 block 可见时生成。
- Hook 与 Patch 的窄屏正文使用 width-aware 高度和 bounded preview；Patch 在 range 起点前只推进 wrapped-row 索引，不构造 styled diff lines。
- Height cache 有硬上限；raw mode 绕过 normal fullscreen folding，保持 copy-friendly projection。

### 3.3 Output block folding 与 lifecycle

- Typed contract 包含 `OutputBlockKey`、thread-qualified `OutputBlockId`、lifecycle、header、bounded preview、available/omitted line count 和 ranged body。
- 已覆盖的主要 block：
  - Grouped exec / unified exec。
  - MCP tool call。
  - Web search。
  - Patch/file change。
  - Hook activity。
  - Collaboration spawn/send/wait/close activity。
  - Image generation result。
  - Hydrated或其他 structured tool result。
- Auto policy：running 使用最多两行 preview，failure/cancelled/stopped 使用最多三行 diagnostic tail，成功长输出默认 summary；短 UserShell 保持偏展开行为。
- Manual expanded/collapsed intent 按 thread 隔离，使用有界 LRU；streaming 和 completion 不覆盖用户 intent。
- 同 ID lifecycle fragments 在 fullscreen 保留首次位置并更新同一个 logical block；inline 继续保持线性历史语义。
- 相邻 compact activity blocks 使用 dense spacing；user/assistant 内容与 activity 之间保留语义分隔。
- Disclosure 只在确有可获得隐藏正文时出现；mouse header click 和 keyboard focus/toggle 使用 stable `OutputBlockId`。
- Detailed transcript、export、native scrollback 和 editor projection 不读取 normal fullscreen fold state。

### 3.4 Logical frame、cell diff 与 terminal lifecycle

- Fullscreen 每次 draw 仍构造当前尺寸下完整且确定的 logical frame；下一 buffer 会先清为默认 cells，再渲染所有可见 surface。
- `custom_terminal` 比较 presented/next buffer，并只提交变化 cells；相同帧不会重写 viewport。
- Repaint 支持 incremental、forced full 和 invalid-baseline recovery。
- Buffer、cursor 和 backend output 作为一次提交处理；只有最终 backend flush 成功后才 swap presented buffer。
- Backend write/flush 失败不会晋升 baseline；下一成功帧强制 full repaint。
- 外层 synchronized-update 的 begin/end/flush 失败同样会使 baseline 失效。
- Resize、viewport origin 变化、alternate-screen 进入、外部程序和 out-of-band terminal write 会使 baseline 失效。
- Alternate screen 使用 depth owner；mouse capture、raw mode、cursor、event stream、外部程序、正常退出和 panic 都有恢复路径。
- Alternate-screen 进入和最终 owner 退出都使用逆向补偿事务；失败不会提前提交错误的 viewport、depth 或 active 状态，补偿失败时保留 ownership 供 rollback/exit 重试。
- FocusLost 现在进入 `TuiEvent`，fullscreen 会取消依赖坐标的 pointer state。

### 3.5 Agent strip 与鼠标交互

- Agent strip 从 `AgentNavigationState` 派生，不复制 thread lifecycle；身份始终使用 `ThreadId`。
- Candidate 包含 Main、running、attention/failed 和 displayed thread，保持 first-seen spawn order。
- 宽度不足时依次使用 compact label、优先候选、`+N` 和极窄摘要；截断遵循 grapheme/display width。
- 点击 displayed thread 是 no-op；其他 item 复用 `AppEvent::SelectAgentThread(ThreadId)`，`+N` 打开完整 picker。
- 每帧 `MouseHitMap` 记录 terminal size、frame id、layer、Rect 和 stable action；成功 frame 后才发布。
- Mouse 支持：
  - Transcript wheel、fractional speed 和 burst acceleration。
  - 新内容提示点击。
  - Scrollbar track click 和 thumb drag。
  - Output block press/release/toggle。
  - Agent item、overflow 和 popup/list row click。
  - Popup wheel routing。
  - Composer 单击光标定位。
  - Transcript drag selection、visible copy 和 copy-on-select。
  - 安全 link/file modifier-click。
- Modal/popup layer 会屏蔽底层 regions；resize、thread switch、FocusLost 和 stale frame 会取消不再可信的 gesture。

### 3.6 Transcript review、搜索与导出

- Transcript overlay 继续使用 source/full projection，不维护第二份 normal fullscreen folding state。
- `/` 打开 search editor；Enter 接受，Esc 恢复搜索前 anchor；`n/N` 循环匹配并高亮 selected match。
- Search source 优先使用 persisted entry identity；local cells 通过 overlay 的 prepend/consolidation remap 保持匹配，active tail 通过 revision 标识。
- Previous/next prompt action 按 user prompt 语义位置跳转，不在边界循环。
- `[` 临时恢复 native scrollback 并写入经过 terminal-control sanitize 的完整 transcript；返回后重新进入 fullscreen 并重绘。
- `v` 将完整 transcript 写入临时文件并交给 `$VISUAL` / `$EDITOR`，复用外部程序 terminal restore 流程。
- Transcript export、native review、editor review 和 fullscreen→inline 重建忽略 fold intent，使用完整可用 projection。

### 3.7 Startup health 与兼容回退

- 保存的 fullscreen preference 在进入 alternate screen 前写入版本化 health marker。
- 首个成功 frame 启动短稳定窗口；稳定窗口后的成功 frame 或正常退出清除 marker。
- 同版本连续两次未完成启动后自动使用 inline；marker 按进程隔离，稳定进程不会删除其他仍存活实例的记录；显式 `/tui fullscreen` 清除 stale failure 并重试。
- 已实现非 TTY、`TERM=dumb` 和 iTerm2 tmux control mode 的 inline fallback。
- `mouse_mode = off` 不开启 capture；`scroll` 只分发 wheel；capture failure 保留 keyboard/fullscreen 主路径。

## 4. 增量渲染边界

当前实现对应设计中的三个层次：

| 层次 | 当前状态 |
| --- | --- |
| Transcript 物化 | 已实现 viewport-lazy lines、height cache、bounded preview 和 ranged expanded body。 |
| Logical frame composition | 首期按设计完整构造可见屏幕，保证默认空白、样式、光标和 hit map 正确。 |
| Terminal commit | 已实现双 buffer cell diff、zero-update frame、forced full repaint 和失败后的 baseline recovery。 |

因此，“每帧只渲染变动”当前指向 terminal I/O 增量，而不是只调用发生变化的 widget。滚动、resize 或 reflow 改变大量 screen cells 时产生大范围 diff 是正确行为。

`FrameDamage`、surface revision、从 presented buffer 复制未变化 surface 和 partial-composition differential fuzzing 尚未实现。这是设计明确列出的二期 CPU 优化，不是首期 fullscreen 正确性的缺口；在 profiling 证明 logical-frame composition 是瓶颈前不启用。

## 5. 验证记录

### 5.1 定向构建与测试

已经通过的主要验证包括：

- `cargo check -p codex-tui --tests`。
- Fullscreen viewport follow/pinned/unseen、per-thread state 和 semantic anchor tests。
- Stable transcript identity 的 append、prepend、explicit ID 和 active-cell tests。
- Exec、MCP、search、patch、hook、collaboration folding contract 与 ranged-body tests。
- Folding auto/manual/global/LRU、dense projection、raw bypass 和 lifecycle grouping tests。
- Agent strip candidate、stable order、responsive overflow、Unicode 和 hit-region tests。
- Mouse layer、press/release、drag threshold、stale frame、hover、scroll-only 和 multi-click state tests。
- Transcript scrollbar、selection、safe-link policy 和 fullscreen snapshot tests。
- Transcript search、prompt navigation、native/editor routing 和 export sanitization tests。
- Terminal incremental/full repaint、backend write/flush failure 和 recovery tests。
- Startup health marker、稳定窗口和显式 retry tests。
- `/tui ` 参数候选 snapshot、Up/Down、Tab、Enter 和 fullscreen mouse row-click tests。

UI 变化对应的 intentional `insta` snapshots 已接受；无关 Windows snapshot pending files 不作为本功能更新接受。

### 5.2 TUI crate 完整测试

最近一次完整 `just test -p codex-tui` 记录：

- 3867 个测试执行。
- 3854 个通过。
- 13 个失败。
- 另有 10 个跳过。

当前 13 个失败归类为既有 Windows 测试环境差异，主要包括无法解析 home directory、terminal color/snapshot 差异和 socket 默认地址测试。Fullscreen 新增定向测试通过；没有为使完整测试变绿而接受无关 snapshots。

完整 crate 测试之后的最终 gate 又新增了 external restore/alt-screen 状态同步和窄屏 Patch disclosure 覆盖；`alt_screen` 8/8、Patch 7/7、output-block state 7/7 定向测试通过，`cargo check -p codex-tui` 通过。

该数字是当前工作树的阶段性记录；后续新增测试或修复 Windows harness 后应更新。

### 5.3 全工作区测试

在最终边界收口前的工作区检查点，Windows 主机使用仓库发布并校验的 `rusty_v8 v150.4.0` 资产完成了全工作区 `just test`：

- 14,956 个测试执行。
- 14,857 个通过，其中 1 个在重试后通过。
- 94 个失败，5 个超时，另有 129 个跳过。

失败和超时集中在当前主机环境：缺失可解析的 home directory、Windows sandbox/elevated harness、native root certificate、Unix socket 平台用例、中文 Windows PTY 输出及既有 snapshot/terminal 差异。`codex-tui` 中仍是前述同一批 13 个既有 Windows 环境失败；本次新增 fullscreen、folding、mouse、projection、startup health、`/tui` 和 terminal diff 用例全部通过。

随后对最终审计修复重新执行了 `just test -p codex-config`（279/279 通过）和上述完整 `codex-tui` 测试；没有再次运行与这些局部改动无关的全工作区套件。

### 5.4 交互 smoke

此前使用 trace log 和独立 log directory 验证过：

- Fullscreen 启动、固定 composer 和 transcript 独立滚动。
- Pinned 状态的新内容提示及回到底部。
- `/tui` 切换和 alternate-screen 退出恢复。
- Mouse capture 与 `/exit` 后的 screen/cursor/terminal mode 恢复。

Prompt navigation、native scrollback、editor export、复杂 terminal hosts 和 mouse capability fallback 目前以自动化覆盖为主，仍需要在最终发布前完成 Linux/macOS/Windows 及 tmux/ConPTY 人工矩阵验收。

## 6. 后续增强与已知边界

### 6.1 首期之后的交互增强

- Composer 当前支持 mouse 光标定位，但尚未实现完整 drag selection、Shift+click、double-click word 和 triple-click logical-line selection。
- Transcript selection 当前覆盖可见投影的 drag/highlight/copy；跨 resize 的 cell/logical-line/grapheme 级 selection 保持和 viewport 边缘 auto-scroll 仍可增强。
- Output-block keyboard focus/toggle、fullscreen top/bottom 和 footer hint 已接入统一可配置 pager keymap；collapse/expand-all command 仍可增强。
- Agent switch 已有 pending visual、stable event path 和连续 selection event 的 last-target coalescing；真正跨异步 attach 的可取消 single-in-flight switch 仍可单独加强。
- Popup/list 已支持 row click 与 wheel；hover-only selection、多选 checkbox 与 outside-dismiss policy 尚未统一覆盖所有 bottom views。
- Fullscreen→inline 和 native review 已使用完整 projection；超长 transcript 的分块进度、backpressure 和用户可配置 hard cap 仍需进一步工程化。

### 6.2 Capability 与兼容性

- 尚未形成单一 `EffectiveTuiCapabilities` 值对象；render mode、mouse、repaint、screen reader 和 terminal profile 的最终决策仍分布在 config/lib/tui 层。
- `/tui` 查询还未完整展示 requested/effective mode、所有 downgrade reason、startup fallback 和 terminal profile。
- Screen reader 强制 inline、`full → scroll → off` 自动探测、ConPTY 残影 profile、tmux mouse 状态和 OSC 52 backend/长度上限仍需统一。
- JetBrains、VS Code、SSH、GNU screen、iTerm2 tmux control mode 和不同 ConPTY 版本仍需专用或人工 harness。

### 6.3 二期性能工作

- Damage-guided partial logical-frame composition。
- Surface revision、dirty rect 与 z-order invalidation。
- 完整 composition 与 partial composition 的随机差分测试。
- 长 transcript、10K blocks、单字符 streaming、spinner、resize 和 full repaint 的固定性能门槛与无正文 telemetry。

这些后续项不改变当前首期的核心不变量：inline 默认行为保持；fullscreen 固定 bottom surface；source transcript 不重写模型上下文；每帧 logical buffer 完整；terminal 只提交变化 cells；baseline 不可信时 full repaint；折叠状态只属于 fullscreen UI。
