# Fullscreen TUI 上下文与折叠交互改进设计

## 1. 状态

本文是以下设计的增量补充：

- [tui-fullscreen-design.md](tui-fullscreen-design.md)
- [tui-fullscreen-output-folding-design.md](tui-fullscreen-output-folding-design.md)

状态：**Proposed，尚未实现**。

本文以 Claude Code 当前 fullscreen 交互截图作为行为参考，但不要求逐像素复制。目标是将其中五个有效交互落到 Codex 已有的 semantic viewport、typed output block、mouse hit map、keymap 和 transcript projection 架构中：

1. 离开 transcript 底部后始终显示可操作的 `Jump to bottom` 提示。
2. Expanded output block 使用连续的弱对比背景，点击背景区域可以折叠整块。
3. Transcript 顶部显示当前 viewport 所属的最近一条用户指令。
4. 默认隐藏无标签的纯装饰 turn divider，但保留 `Worked for …` 和 runtime metrics 等有信息的 divider。
5. 将单行 agent strip 替换为 statusline 下方的可折叠 agent tree，每个代理独占一行，并延迟清理完成节点。

本文只改变 fullscreen normal view。Inline、detailed transcript、native scrollback、export、rollout 和模型上下文保持不变。

## 2. 当前体验缺口

### 2.1 离开底部后缺少稳定的返回入口

当前 fullscreen 只在 pinned viewport 累积了新 item 时显示：

```text
↓ N new items · click or <bottom binding> to follow
```

如果用户只是向上滚动、此后没有新内容，界面没有持续可见的返回底部入口。用户需要记住 `Ctrl+End`，也无法从视觉上确认当前处于 pinned 状态。

### 2.2 Expanded block 的边界和可点击范围不够明确

当前 disclosure 主要依靠 header indicator 和 header hit region。展开后 body 与普通 transcript 内容视觉接近，而且只能点击 header 收起。对于长命令输出，header 可能已经滚出 viewport，用户缺少就地收起入口。

### 2.3 长输出中缺少当前用户指令上下文

当一个 turn 产生大量 tool/activity output 时，原始 user prompt 会滚出 viewport。屏幕上只剩执行记录，用户很难确认这些工作对应哪条指令。

### 2.4 纯装饰 turn divider 过多

`FinalMessageSeparator` 在没有 elapsed/runtime label 时仍渲染整行横线。连续工作流中，这类横线会切碎 transcript。另一方面，以下 divider 含有实际信息，必须保留：

```text
─ Worked for 20m 35s ─────────────────────────────
─ Local tools: 8 calls (4.2s) • Inference: … ─────
```

因此默认策略必须按 divider 的语义分类处理，不能无差别隐藏。

### 2.5 Agent strip 无法表达层级和完成态

当前 agent strip 将 Main 和所有 subagent 压在一行，层级关系、父子归属和较长 agent path 都不清晰。代理完成后如果立即消失，用户来不及确认结果；如果永久保留，又会持续占用空间。当前 strip 位于 composer 上方，也与 statusline 的 thread 上下文分离。

## 3. 设计原则

1. **语义状态优先。** 是否 follow bottom、当前 prompt、output block identity 和 divider 类型必须来自语义 projection，不从屏幕文字反推。
2. **Chrome 不进入 transcript source。** Sticky prompt、jump action 和背景只属于 fullscreen presentation，不进入复制、export、native scrollback 或模型上下文。
3. **键鼠等价。** 可点击动作必须有 effective keymap 对应路径；提示不得硬编码不可用按键。
4. **不破坏 semantic anchor。** Chrome 出现、block toggle、divider filtering 和 resize 后保持用户正在阅读的内容。
5. **有界且 viewport-lazy。** 不为 sticky prompt 或 expanded background 物化完整 transcript/body。
6. **主题语义而非硬编码颜色。** “灰色背景”由 theme token 表达；不能硬编码白色前景或假设深色终端。
7. **优先复用现有抽象。** 继续使用 `FullscreenViewports`、`FullscreenTranscriptProjection`、`FullscreenOutputBlocksState` 和 `MouseHitMap`。

## 4. 目标屏幕组成

当用户正在一个长 turn 中间阅读历史时：

```text
┌──────────────────────────────────────────────────────────────────┐
│ › 根据 diff 检查还有哪些地方可以改成相对路径                    │ sticky prompt
├──────────────────────────────────────────────────────────────────┤
│ transcript content                                               │
│                                                                  │
│ ▾ Bash(cd … && ninja -C build tests)                             │
│ ░ [14/20] Building CXX object …                              ░   │ expanded surface
│ ░ [15/20] Building CXX object …                              ░   │
│ ░ ninja: build stopped: subcommand failed.                   ░   │
│                                                                  │
│                 Jump to bottom  Ctrl+End ↓                       │ follow action
├──────────────────────────────────────────────────────────────────┤
│ › composer                                                       │
│ gpt-5.6 · medium · project · Context 1% used · Main [default]    │ statusline
├──────────────────────────────────────────────────────────────────┤
│   ▾ main                                      ● Working 4m 12s   │
│ › ├─ ▾ /root/agent1 (+1)                     ✓ Finished          │ agent tree
│   │   └─ /root/agent1/sub1                   ● Working 58s       │
│   └─ /root/agent2                            ○ Ready             │
└──────────────────────────────────────────────────────────────────┘
```

如果 pinned 期间出现新内容：

```text
             3 new items · Jump to bottom  Ctrl+End ↓
```

如果 divider 带有统计信息，默认仍然显示：

```text
─ Worked for 20m 35s ─────────────────────────────────────────────
```

## 5. Follow-bottom affordance

### 5.1 显示条件

`Jump to bottom` 的可见性只由 viewport 状态决定：

| Viewport 状态 | 显示 |
| --- | --- |
| `FollowBottom` | 隐藏 |
| `Pinned` 且无新内容 | `Jump to bottom <binding> ↓` |
| `Pinned` 且有新内容 | `<N> new items · Jump to bottom <binding> ↓` |
| Modal 独占 transcript 输入 | 隐藏或由 modal 自己提供返回动作 |

它不能依赖 `unseen_items > 0`。内容缩短或 resize 后，如果 pinned anchor 已被夹取到实际底部，viewport 应规范化为 `FollowBottom`，避免显示一个无效按钮。

### 5.2 文案和响应式压缩

宽屏：

```text
Jump to bottom  Ctrl+End ↓
3 new items · Jump to bottom  Ctrl+End ↓
```

窄屏按顺序压缩：

1. 去掉 `new items` 的名词，仅保留 `+N`。
2. 将 `Jump to bottom` 缩为 `Bottom`。
3. 极窄时只显示 `<binding> ↓`。

Binding 必须从 `transcript.scroll_bottom` 的 effective keymap 获取。没有可展示 binding 时只显示 `Jump to bottom ↓`。

### 5.3 布局

Follow action 使用一行 `TranscriptChrome` area，位于 transcript content 与 fixed bottom surface 之间。该行仅在 pinned 时存在，不覆盖 transcript 文本。

Chrome 高度变化后：

- pinned viewport 的 top semantic anchor 不变；
- `FollowBottom` 始终使用不含 follow row 的完整 transcript 高度；
- 显示或隐藏 action 不得形成 pinned/follow 状态振荡；
- 极小高度优先保留 modal/composer，再保留 follow action，最后才保留 sticky prompt。

### 5.4 交互

- 整个提示 pill 注册现有 `MouseAction::FollowTranscriptBottom`。
- 点击、`Ctrl+End` 或任何 remapped bottom action 都调用同一个 `follow_bottom(thread_id)`。
- 成功后清除当前 thread 的 unseen count，并在下一帧隐藏提示。
- Hover/pressed 只改变 chrome 样式，不改变 viewport。
- `mouse_mode = "scroll"` 时提示仍显示，但不注册 click action；键盘路径保持可用。

## 6. Sticky user prompt

### 6.1 语义

顶部提示不是简单显示“整个会话最后一次输入”，而是显示**当前 viewport 所属 turn 的上下文 prompt**：

1. 从 projection 中选择 start row 小于 transcript content top 的最后一个 committed `UserHistoryCell`。
2. 如果该 prompt 自身仍在可见区域，不额外显示 sticky row。
3. Follow bottom 时通常得到最近一次用户输入；查看旧历史时得到对应旧 turn 的 prompt，避免误导。
4. Queued draft、composer 当前文本、synthetic system message 和 active assistant cell 都不能成为 sticky prompt。

Projection 为 user prompt 暴露稳定的 `TranscriptEntryId`、row range 和一行 bounded label。不要在 renderer 中反复 downcast 并重新扫描完整 transcript。

### 6.2 文本归一化

- 多行输入合并为单行，换行和连续空白折叠为一个空格。
- 过滤 terminal control、OSC、CSI 和不可显示控制字符。
- 按 grapheme/display width 截断，保留前缀 `› `。
- 只含图片时显示 `› User message with N images`。
- 文本与图片混合时优先显示文本，不附加文件系统路径或 URL。
- 最大保存量为一个受硬上限约束的 label，不复制完整 prompt。

### 6.3 布局与样式

Sticky prompt 使用 transcript 顶部一行 chrome，内容区域从其下一行开始。它使用 theme-derived muted background 和默认 foreground：

- 深色主题表现为低对比灰色背景；
- 浅色主题使用对应的浅色 surface；
- 无颜色/单色终端使用 dim + 左侧 `›`，不依赖背景色表达语义；
- 不绘制贯穿全屏的额外 separator line。

Sticky row 出现或消失时保持 content top semantic anchor。极小高度下可以隐藏 sticky row，但不能隐藏 follow action 或 composer。

### 6.4 首期交互范围

首期 sticky prompt 只提供上下文，不注册点击动作，避免与 text selection 和 prompt navigation 建立第二套语义。Detailed transcript 中继续使用已有 previous/next prompt action。

后续如果需要点击回到 prompt，应新增稳定的 `JumpToTranscriptEntry(TranscriptEntryId)`，不能用 row index。

## 7. Expanded output block surface

### 7.1 视觉

Expanded block 的 header 和所有当前可见 body rows 共同形成连续 surface：

- 使用 semantic token `expanded_output_background`；
- background 填充 block content rect 内的空白 cell，而不只给有文字的 spans 设置 style；
- header 保留 `▾` disclosure；
- collapsed/summary block 不使用整块背景；
- 相邻 expanded blocks 各自保持独立 surface，不绘制额外横线；
- viewport 只绘制可见 block range，不能为了背景物化 offscreen body。

建议 surface 使用 transcript content 左右 inset，而不是覆盖 scrollbar 列或整个 terminal。链接、diff 颜色、warning/error foreground 在背景上仍需满足对比度。

### 7.2 点击范围

Expanded 状态下，所有已绘制灰色区域都注册同一个稳定 action：

```text
ToggleOutputBlock(OutputBlockId)
```

因此 header 已滚出 viewport 时，用户仍可点击任意可见灰色区域收起。Collapsed 状态仍只有 header row 可展开。

命中优先级：

1. Modal/popup。
2. Block 内安全 URL/file link。
3. Scrollbar 和 transcript chrome。
4. Expanded block collapse surface。
5. Transcript text-selection surface。

### 7.3 与选择手势的冲突

Expanded body 的 mouse down 先记录 pending block action：

- 未超过 drag threshold 且在同一 block release：collapse。
- 超过 drag threshold：取消 toggle，转换为 transcript selection。
- Link hit region：按 link policy 处理，不 toggle。
- Resize、thread switch、block replacement 或 stale frame：取消。

为了保持单击即时折叠，expanded body 不承诺双击选词/三击选行；需要复制时使用拖选或 detailed transcript。Header 的既有点击语义不变。

### 7.4 Viewport 行为

- Follow bottom 下 collapse/expand 后继续贴底。
- Pinned 下保持 top semantic anchor。
- 如果 anchor 位于即将隐藏的 body，折叠后投影到该 block header。
- 整块 body 位于 viewport 上方时，折叠通过语义高度差保持当前顶部内容。
- Background 和 hit rect 来自同一次成功绘制结果，不能根据预估 height 注册。

## 8. Turn divider 默认策略

### 8.1 Divider 分类

`FinalMessageSeparator` 必须向 fullscreen projection 暴露语义分类，而不是让 projection 检查渲染后的字符：

```rust
enum TurnDividerKind {
    Plain,
    Labeled,
}
```

以下任一内容存在时为 `Labeled`：

- `Worked for <duration>`；
- local tool/API/WebSocket/stream runtime metrics；
- 后续加入的其他明确 turn metadata。

Fullscreen normal rich projection 默认只显示 `Labeled` divider。`Plain` divider 贡献 0 行；不是渲染为空白行。这样才能真正消除中间分隔。

### 8.2 作用域

该设置只影响 fullscreen normal rich projection：

| Surface | 是否受影响 |
| --- | --- |
| Fullscreen normal rich view | 是 |
| Fullscreen raw mode | 否 |
| Detailed transcript | 否 |
| Inline scrollback | 否 |
| Native scrollback review/export/editor export | 否 |
| Rollout/model context | 否 |

隐藏 divider 后如果 viewport anchor 正好指向该 cell，按既有失效规则选择后继 semantic item，再夹取到边界。

Divider 分类属于 projection 的固定规则，不引入额外运行时状态。

## 9. Statusline 下方 agent tree

本节替代主设计中的单行 agent strip 目标。`tui-fullscreen-design.md` 第 7、8、10、13、14、19、21 和 22 节中与 agent strip 冲突的描述，以本节为准。

### 9.1 布局与隐藏规则

Agent tree 属于 fixed bottom surface，渲染在 composer/statusline 之后、终端底边之前：

```text
transcript
├─ composer / active bottom view
├─ statusline
└─ agent_tree_area
```

每个可见节点独占一行。Main 是树根，subagent 按 parent thread identity 和 stable spawn order 组成 preorder tree。

当可见候选集中只剩 Main 时，整个 `agent_tree_area` 高度为 0：

- 不显示 `Agents` 标题；
- 不显示 Main 单独一行；
- 不保留 separator、padding 或空白占位；
- 不生成 agent tree hit region；
- composer 和 statusline 直接贴近终端底边。

只要存在一个需要展示的 subagent，Main 根节点和 agent tree 一起出现。Modal/popup 空间不足时可以临时隐藏整棵树；modal 关闭后恢复此前 fold、selection 和 scroll state。

### 9.2 行模型与视觉

```rust
struct AgentTreeRow {
    thread_id: ThreadId,
    parent_thread_id: Option<ThreadId>,
    agent_path: String,
    depth: usize,
    status: AgentTreeStatus,
    is_selected: bool,
    is_expanded: bool,
    descendant_count: usize,
}
```

展开示例：

```text
  ▾ main                                      ● Working 4m 12s
› ├─ ▾ /root/agent1 (+1)                     ✓ Finished
  │   └─ /root/agent1/sub1                   ● Working 58s
  └─ /root/agent2                            ○ Ready
```

折叠示例：

```text
  ▾ main                                      ● Working 4m 12s
› ├─ ▸ /root/agent1 (+1)                     ✓ Finished
  └─ /root/agent2                            ○ Ready
```

规则：

- `▾` / `▸` 只为有后代的节点显示。
- `(+N)` 表示后代总数，展开和折叠时都保留。
- 当前 displayed thread 使用左侧 `›` 与 selected style；不能只依赖颜色。
- 状态使用既有语义：`Working`、`Needs input`、`Ready`、`Finished`。
- Working elapsed 来自 thread turn 的原始开始时间，切换 thread 不得重新从 0 秒开始。
- Agent path 按 display width 截断，优先保留末段；完整 path 可在 picker/detail 中查看。
- 树枝字符在 Unicode 不可靠时降级为 ASCII `|--` / `\--`。

### 9.3 Fold 与选择交互

- 点击 disclosure glyph 只展开或折叠该节点，不切换 thread。
- 点击行内其他区域发送现有 `SelectAgentThread(ThreadId)`。
- 点击已 selected 行不发重复切换请求。
- Fold state 属于 fullscreen presentation，按 root session 和 `ThreadId` 保存。
- 新增一级 subagent 默认可见；新 parent 首次出现时默认 expanded。
- Fold 只改变树的可见行，不改变 `/subagents` picker、后台执行、通知或 Alt+Left/Right 的 stable traversal。
- 折叠子树中存在 `Needs input` 时，父行必须显示聚合 attention，不能把待处理状态完全藏住。

### 9.4 Finished 节点延迟清理

Finished 节点不立即从 agent tree 消失。使用固定的 `FINISHED_AGENT_RETENTION = 30s` presentation retention；不增加用户配置，也不显示倒计时。

状态机：

```text
Working
  │ completed
  ▼
FinishedVisible
  ├─ 当前未选中 → deadline = now + 30s
  └─ 当前已选中 → deadline = None
                          │ 切换离开
                          └─ deadline = now + 30s

FinishedVisible + deadline
  │ 再次被选中
  └─ deadline = None，旧 timer/generation 失效
                          │ 再次切走
                          └─ 重新获得完整 30s

deadline 到期且仍为 Finished、未选中、generation 匹配
  └─ 从 agent tree presentation 中移除
```

补充规则：

- Main 永不自动清理。
- `Working`、`Needs input` 和其他 actionable 状态不启动清理。
- Finished 节点重新工作时立即取消 deadline 并递增 generation。
- 每次重新选择 Finished 节点都重置 retention；不是暂停并保留剩余秒数。
- 选择 Finished 节点期间无限保留；只有切走后才开始完整 30 秒。
- Parent 自己完成但仍有可见后代时作为结构节点保留。最后一个后代移除后，再按 parent 自己的 selection/deadline 状态决定是否移除。
- 自动清理只影响下方 agent tree；thread、transcript 和 `/subagents` picker 数据不删除。
- Deadline callback 执行前重新检查 lifecycle、selection、root session、generation 和 descendant visibility，旧 callback 不得删除已恢复工作的节点。

### 9.5 高度、滚动与调度

- Agent tree 最大高度为终端可用高度的三分之一，并至少为 1 行；超出后区域内部滚动。
- Selected、Needs input 和最新进入 Working 的节点必须能滚入可见区域。
- Tree scroll 不改变 transcript viewport；滚轮按 mouse position 路由。
- Retention 不按帧轮询。状态只维护最早 deadline，使用一次 delayed frame/event；节点选择、完成或恢复工作后重新计算。
- 不显示 `30s`、`29s` 等倒计时，避免每秒产生无意义 terminal diff。
- 只有 row model、fold、selection、status 或 deadline 到期变化时重建 tree layout。

### 9.6 空树规范化

每次 agent lifecycle、fold、selection、deadline 或 root session 变化后执行：

1. Prune 已到期且满足清理条件的 Finished presentation nodes。
2. 保留仍有可见后代所需的结构 ancestors。
3. 构造 preorder visible rows。
4. 如果 rows 除 Main 外为空，则将整个 agent tree state 规范化为 hidden。
5. Hidden/visible 转换只改变 bottom surface height，不重置 transcript semantic anchor。

## 10. 组合布局与 interaction layer

Fullscreen frame 将主区域拆为：

```text
full area
├─ sticky_prompt_area       0 或 1 行
├─ transcript_content_area  剩余高度
├─ follow_action_area       0 或 1 行
└─ fixed_bottom_surface
   ├─ composer / active bottom view
   ├─ statusline
   └─ agent_tree_area       0..bounded 行
```

计算顺序：

1. 计算 composer、statusline 和 bounded agent tree 高度。
2. 根据 viewport semantic state 决定 follow row。
3. 根据 content top 和 prompt metadata 决定 sticky row。
4. 对极小高度应用 chrome 优先级。
5. 使用最终 transcript content height 更新 semantic viewport。
6. 只物化可见 transcript rows。
7. 绘制 block background、文本、chrome、scrollbar 和 hit regions。
8. 成功提交 frame 后原子发布 hit map。

新增 chrome 不进入 `FullscreenLayoutIndex`。它们只改变可用 viewport height；跨帧位置仍由 semantic anchor 恢复。

## 11. 数据与模块改动建议

### 11.1 `fullscreen_viewport.rs`

- 暴露当前 thread 是 `FollowBottom` 还是 `Pinned`。
- 提供规范化操作：当 pinned top 已到 `max_top` 时恢复 follow。
- Follow row 高度变化使用同一个 semantic anchor update 路径。

### 11.2 `fullscreen_transcript_projection.rs`

- 在 owned cached layout 中记录 bounded prompt descriptors：
  - `TranscriptEntryId`
  - item start/end row
  - 单行 sanitized label
- 为可见 output block 暴露精确的 painted row range。
- 默认过滤 `Plain` `FinalMessageSeparator`，保留 `Labeled` divider。
- Prompt label、divider 分类和 block range 与 layout revision 一起更新。

### 11.3 `fullscreen_render.rs`

- 负责 sticky/follow chrome area composition。
- 对 visible expanded block rect 填充 background。
- 从实际 painted rect 生成 whole-surface toggle regions。
- 保证 chrome、scrollbar、link 和 selection 的 hit priority。

### 11.4 `fullscreen_mouse.rs` / `fullscreen_interaction.rs`

- 复用 `FollowTranscriptBottom` 和 `ToggleOutputBlock(OutputBlockId)`。
- 为 expanded block surface 支持 click-to-toggle、drag-to-select 的统一 gesture behavior。
- 不因 hover 或未改变状态的 click/wheel 请求多余 frame。

### 11.5 Agent tree modules

- 新建 `fullscreen_agent_tree.rs` 与独立 sibling tests，不继续扩张已有 600+ 行 `fullscreen_agent_strip.rs`。
- `AgentNavigationState` 继续拥有 stable thread identity、parent relationship、metadata 和 lifecycle。
- `FullscreenAgentTreeState` 只拥有 fold、tree scroll、Finished retention deadline/generation 和 presentation cache。
- 旧 strip renderer/hit map 在 tree 启用后删除，不能同时维护两套 agent UI。
- Agent tree 使用已有 `SelectAgentThread(ThreadId)`；新增 disclosure action 携带 stable `ThreadId`。

## 12. Cache 与性能要求

- Sticky prompt 查询必须使用 cached projection metadata；滚动一行不能重新扫描完整 transcript。
- Expanded background 成本为 `O(visible block rows)`。
- Whole-surface hit regions 数量为 `O(visible expanded blocks)`，不能逐字符或逐 cell 建 region。
- Divider filtering 在 layout build 时完成；纯滚动帧复用 layout。
- Active streaming cell 可以更新 prompt/block visible metadata，但不能使 finalized transcript cache 全部失效。
- Chrome hover/pressed 只 damage 对应行或 rect；frame scheduler 继续 coalesce 高频事件。
- Agent tree retention 使用单个 earliest-deadline 调度，不为每个 Finished node 启动独立 animation loop。
- 只剩 Main 时 agent tree render/layout/hit-map 成本为 0。
- 指标可记录 sticky visible、follow action visible、expanded surface count、projection cache hit 和 toggle latency，但不能记录 prompt/output 文本。

## 13. 测试方案

### 13.1 Follow action

- Pinned 且无新内容仍显示。
- Pinned 且有新内容显示组合文案。
- Follow bottom 隐藏。
- Click 与 effective bottom key 产生相同状态。
- Thread switch 分别恢复 pinned/follow 和 unseen count。
- Resize/content shrink 到真实底部后自动隐藏。
- `mouse_mode = scroll/off` 不产生错误 click region。
- Wide/narrow/极小高度 snapshots。

### 13.2 Sticky prompt

- Follow latest long turn 显示最近 user prompt。
- 查看旧 turn 显示与 viewport 对应的旧 prompt，而不是全局最后 prompt。
- Prompt 自身可见时不重复显示。
- 多行、Unicode、wide grapheme、control chars、图片-only 和极窄宽度。
- Pagination prepend、backtrack、consolidation、thread switch 和 resize 后 identity 正确。
- Sticky row 出现/消失时 top semantic content 不跳动。
- Snapshot 不包含完整超长 prompt。

### 13.3 Expanded surface

- Expanded success/running/failure block 的可见 body 有连续背景。
- Collapsed block 不填充背景。
- 点击 header、body 文本旁空白和 body 最后一行都折叠同一个 block。
- Link click 不折叠；drag selection 不折叠。
- Header 已滚出 viewport时 body 仍可折叠。
- Overlay/modal 不 click-through。
- Resize、stale frame、block replacement 和 thread switch 取消 pending click。
- Dark/light/monochrome、narrow/wide 和 Unicode snapshots。

### 13.4 Divider filtering

对同一 source transcript 深度比较 projection：

- Plain divider 在 fullscreen normal rich projection 中隐藏且不占行。
- `Worked for …` divider 显示。
- Runtime metrics divider 显示。
- Inline/raw/detailed/export 输出不变。
- Pinned anchor 位于被隐藏 divider 前后时保持相邻语义内容。
- UI 变化提交并接受对应 `insta` snapshots。

### 13.5 Agent tree

- 只剩 Main 时 tree area 高度为 0，且无标题、padding、separator 和 hit region。
- 第一个 subagent 出现时 Main 与 tree 一起出现；最后一个 subagent 清理后整块隐藏。
- 多层 parent/child、stable preorder、`(+N)`、expanded/collapsed snapshots。
- Disclosure click 只 fold；row click、picker 和 keyboard 使用同一 `ThreadId`。
- Selected Finished 节点不计时；切走后获得完整 retention。
- Deadline 中途重新选中会取消并重置；再次切走重新获得完整 retention。
- Finished 节点恢复 Working 后旧 deadline callback 无效。
- Parent 完成但 child 仍可见时保留结构；最后 child 清理后的 parent 规则正确。
- Needs-input descendant 被折叠时父节点显示 attention。
- Tree 内部滚动不移动 transcript；modal 不 click-through。
- Working elapsed 在线程切换后保持原 turn 基准。

## 14. 分阶段实现

### 阶段 A：语义 metadata 与默认 divider filtering

- 为 prompt 和 turn divider 建立 projection descriptor。
- 默认过滤 `Plain` divider，保留 `Labeled` divider并补充测试。

这是最小可独立落地阶段，不需要改变鼠标协议。

### 阶段 B：Sticky prompt 与 follow action

- 扩展 viewport state 查询。
- 增加两行动态 chrome composition。
- 接入 keymap label、hit map 和响应式 snapshots。

### 阶段 C：Expanded block surface

- 增加 theme semantic background。
- 暴露 visible block rect。
- 实现 whole-surface click、drag selection arbitration 和 link priority。

### 阶段 D：Statusline 下方 agent tree

- 引入 tree row model、parent relationship、fold 和 bounded tree viewport。
- 替换单行 strip，接入 row/disclosure hit regions。
- 实现 Finished retention state machine、single-deadline scheduler 和 empty-tree normalization。
- 覆盖多层树、selected reset、parent retention、只剩 Main 隐藏和 snapshots。

每个阶段保持总 diff 可审查；复杂逻辑阶段控制在 500 行左右，避免继续扩大中央 orchestration module。

## 15. 验收标准

1. 只要用户离开底部，就能看到并点击 `Jump to bottom`，即使没有新内容。
2. Follow action 展示 effective bottom binding，点击和键盘行为一致。
3. 长 turn 中，顶部始终能看到与当前 viewport 对应的最近用户指令；查看旧历史时不会错误显示最新 prompt。
4. Expanded output block 使用连续的弱对比背景；header 不可见时仍能点击可见背景折叠。
5. Block link 和拖选不会误触 collapse；modal/resize/stale frame 不 click-through。
6. Fullscreen normal view 默认隐藏纯横线，但保留 `Worked for …` 和 runtime metrics divider。
7. 默认 divider filtering 不改变 inline、raw、detailed transcript、export、rollout 或模型上下文。
8. Chrome、divider filtering 和 block background 不使纯滚动退化为完整 transcript 扫描。
9. Linux、macOS、Windows/ConPTY 以及 dark/light/monochrome terminal 的最终 screen 都有自动化或明确人工验收记录。
10. Agent UI 位于 statusline 下方，每个可见 agent 独占一行并支持树状折叠。
11. Finished agent 延迟 30 秒清理；selected 时不计时，重新选中会重置，切走后从完整 30 秒重新开始。
12. 只剩 Main 时整个 agent tree 完全隐藏且不占高度。

## 16. 明确不做

- 不把 Claude Code 的颜色值、字体或固定按键直接复制进 Codex。
- 不让 sticky prompt 进入模型上下文或写回 transcript source。
- 不让隐藏 divider 删除 rollout/history 数据。
- 不为 whole-surface click 一次性物化 expanded full body。
- 不在首期让 sticky prompt 点击跳转或增加新的全局 prompt-navigation key。
- 不因 agent tree presentation 清理而删除 thread、transcript 或 picker 数据。
- 不显示 Finished retention 倒计时。
- 不改变 inline 默认渲染模式。
