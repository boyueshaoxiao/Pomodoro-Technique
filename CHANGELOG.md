# 更新日志

## [V2.0-P0] - 2026-12-15

### 新增
- **JSON 数据版本管理**：`Persist.schema_version`（当前 v1），旧文件无版本字段时按 v1 载入并补默认值。
- **数据迁移框架与失败保护**（`rust/src/store.rs`）：
  - `load()` 返回 `(Persist, LoadReport)`，报告 `Loaded / Fresh / Migrated / CorruptBackup / VersionTooNew`。
  - 数据损坏时备份原文件为 `data.json.bak-<时间戳>-corrupt`，用默认数据启动，不再静默清空（满足需求 §17.1）。
  - 迁移前备份为 `data.json.bak-<时间戳>-before-migrate`，迁移成功后才原子替换。
  - 版本高于程序时不降级、不覆盖，只读载入并提示。
  - UI 首帧以 toast 显示加载报告。
- **任务管理基础**（需求 §5）：
  - `Task` / `TaskPriority` / `TaskStatus` 模型（§14.2），全部 `#[serde(default)]` 兼容旧数据。
  - 新建任务抽屉：名称、描述、优先级、预计番茄数、可选截止日期（`date_select`/`time_select` 组件）。
  - 任务列表：关键词搜索、按优先级/状态/截止时间排序、状态快捷轮转、删除二次确认、空状态。
  - 任务状态流转维护完成时间：进入「已完成」记录、离开时清除（§5.5）。
  - 左侧导航新增「任务」页（现为 5 页：计时/提醒/任务/统计/设置）。

### 变更
- 页面索引：`0=计时 1=提醒 2=任务 3=统计 4=设置`（提醒页索引 1 不变）。
- `State` 增加 `tasks` 字段，`from_persist`/`to_persist` 双向承载。

### 未改动（红线）
- 计时引擎 `Pomodoro::tick()`、提醒引擎 `Freq::next_after()` 与到点逻辑、`Session` 结构、托盘/单实例/自启、绿色版发布方式。

### 验证
- `cargo fmt` / `cargo check` / `cargo test`（12 passed）/ `cargo build --release` 全通过。
- 旧数据升级回归：构造 V0.1 老 `data.json`（无 version/tasks/power）载入→保存，原提醒/设置/记录/计时字段逐项不变，生成迁移前备份。
- 真机：任务新建表单抽屉正确渲染；校验生效（空名称点击创建提示「任务名称不能为空」）；用户真实数据升级后 3 提醒 + 12 专注记录完好，新增 `schema_version: 1` 与空 `tasks`。
