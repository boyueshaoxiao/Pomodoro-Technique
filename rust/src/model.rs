//! 数据模型：提醒、频率、番茄阶段、统计与设置。
use chrono::{Datelike, Duration, Local, NaiveDate, NaiveDateTime};
use serde::{Deserialize, Serialize};

/// 当前本地时间（不含时区信息，全程使用本地墙钟时间）。
pub fn now() -> NaiveDateTime {
    Local::now().naive_local()
}

/// 本地墙钟时间 -> 伪时间戳（按 UTC 解释，保证往返一致）。
pub fn to_ts(dt: NaiveDateTime) -> i64 {
    dt.and_utc().timestamp()
}

pub fn from_ts(t: i64) -> NaiveDateTime {
    chrono::DateTime::from_timestamp(t, 0)
        .map(|d| d.naive_utc())
        .unwrap_or_else(now)
}

pub fn clock_text() -> String {
    now().format("%H:%M:%S").to_string()
}

pub fn date_text() -> String {
    let n = now();
    format!(
        "{}年{}月{}日 {}",
        n.year(),
        n.month(),
        n.day(),
        weekday_name(n.weekday().num_days_from_monday())
    )
}

pub fn weekday_name(i: u32) -> &'static str {
    match i {
        0 => "周一",
        1 => "周二",
        2 => "周三",
        3 => "周四",
        4 => "周五",
        5 => "周六",
        _ => "周日",
    }
}

pub fn weekday_short(i: u32) -> &'static str {
    match i {
        0 => "一",
        1 => "二",
        2 => "三",
        3 => "四",
        4 => "五",
        5 => "六",
        _ => "日",
    }
}

/// 提醒频率。
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum Freq {
    /// 仅一次，在指定日期时间。
    Once,
    /// 每天。
    Daily,
    /// 工作日（周一至周五）。
    Weekdays,
    /// 每周指定几天，0=周一 .. 6=周日。
    Weekly(Vec<u32>),
    /// 每月指定日（1-31），超出当月天数时跳到下月。
    Monthly(u32),
    /// 每 N 分钟。
    Interval(u32),
}

impl Default for Freq {
    fn default() -> Self {
        Freq::Daily
    }
}

impl Freq {
    /// 计算 anchor 之后、严格晚于 `from` 的第一次触发时间。
    pub fn next_after(&self, anchor: NaiveDateTime, from: NaiveDateTime) -> Option<NaiveDateTime> {
        let t = anchor.time();
        match self {
            Freq::Once => (anchor > from).then_some(anchor),
            Freq::Daily => {
                let mut d = from.date();
                let mut c = d.and_time(t);
                if c <= from {
                    d += Duration::days(1);
                    c = d.and_time(t);
                }
                Some(c)
            }
            Freq::Weekdays => (0..8).find_map(|i| {
                let d = from.date() + Duration::days(i);
                let c = d.and_time(t);
                (c > from && d.weekday().num_days_from_monday() < 5).then_some(c)
            }),
            Freq::Weekly(days) => {
                if days.is_empty() {
                    return None;
                }
                (0..8).find_map(|i| {
                    let d = from.date() + Duration::days(i);
                    let c = d.and_time(t);
                    (c > from && days.contains(&d.weekday().num_days_from_monday())).then_some(c)
                })
            }
            Freq::Monthly(day) => {
                let (mut y, mut m) = (from.year(), from.month());
                for _ in 0..14 {
                    if let Some(d) = NaiveDate::from_ymd_opt(y, m, *day) {
                        let c = d.and_time(t);
                        if c > from {
                            return Some(c);
                        }
                    }
                    m += 1;
                    if m > 12 {
                        m = 1;
                        y += 1;
                    }
                }
                None
            }
            Freq::Interval(n) => {
                let step = (*n).max(1) as i64 * 60;
                if anchor > from {
                    return Some(anchor);
                }
                let secs = (from - anchor).num_seconds();
                let k = secs / step + 1;
                Some(anchor + Duration::seconds(k * step))
            }
        }
    }

    pub fn label(&self) -> String {
        match self {
            Freq::Once => "仅一次".into(),
            Freq::Daily => "每天".into(),
            Freq::Weekdays => "工作日".into(),
            Freq::Weekly(days) => {
                if days.is_empty() {
                    "每周（未选）".into()
                } else {
                    let s: Vec<String> =
                        days.iter().map(|d| weekday_short(*d).to_string()).collect();
                    format!("每周 {}", s.join(""))
                }
            }
            Freq::Monthly(d) => format!("每月 {} 号", d),
            Freq::Interval(n) => format!("每 {} 分钟", n),
        }
    }
}

fn default_snooze() -> u32 {
    5
}
fn default_true() -> bool {
    true
}
fn default_repeat() -> u32 {
    3
}

/// 一条提醒。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Reminder {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub note: String,
    pub enabled: bool,
    pub freq: Freq,
    /// 基准日期 "YYYY-MM-DD"
    pub date: String,
    /// 基准时间 "HH:MM"
    pub time: String,
    /// 下一次触发（伪时间戳），None 表示不再触发。
    pub next_fire: Option<i64>,
    #[serde(default)]
    pub last_fired: Option<i64>,
    #[serde(default = "default_snooze")]
    pub snooze_min: u32,
    #[serde(default = "default_true")]
    pub sound: bool,
    #[serde(default = "default_repeat")]
    pub repeat_sound: u32,
    /// 弹窗自动关闭秒数。0=需手动关闭；>0=弹出后 N 秒自动关闭。
    #[serde(default)]
    pub auto_close_sec: u32,
    #[serde(default)]
    pub created_at: i64,
}

impl Reminder {
    pub fn new(title: &str, freq: Freq, date: String, time: String) -> Self {
        let mut r = Self {
            id: format!("r{}", now().and_utc().timestamp_millis()),
            title: title.to_string(),
            note: String::new(),
            enabled: true,
            freq,
            date,
            time,
            next_fire: None,
            last_fired: None,
            snooze_min: 5,
            sound: true,
            repeat_sound: 3,
            auto_close_sec: 0,
            created_at: to_ts(now()),
        };
        r.refresh_next(to_ts(now()) - 1);
        r
    }

    pub fn anchor(&self) -> NaiveDateTime {
        let d = NaiveDate::parse_from_str(&self.date, "%Y-%m-%d").unwrap_or_else(|_| now().date());
        let t = chrono::NaiveTime::parse_from_str(&self.time, "%H:%M")
            .unwrap_or_else(|_| chrono::NaiveTime::from_hms_opt(9, 0, 0).unwrap());
        d.and_time(t)
    }

    /// 重新计算下一次触发，起点为 `from`。
    pub fn refresh_next(&mut self, from: i64) {
        self.next_fire = self
            .freq
            .next_after(self.anchor(), from_ts(from))
            .map(to_ts);
    }

    pub fn schedule_text(&self) -> String {
        match self.freq {
            Freq::Once => format!("{} {}", self.date, self.time),
            Freq::Interval(_) => self.freq.label(),
            _ => format!("{} {}", self.freq.label(), self.time),
        }
    }

    pub fn next_text(&self) -> String {
        match self.next_fire {
            None => "不再触发".to_string(),
            Some(t) => human_until(from_ts(t)),
        }
    }
}

/// 距离某个时刻还有多久的人类可读文本。
pub fn human_until(dt: NaiveDateTime) -> String {
    let n = now();
    let secs = (dt - n).num_seconds();
    if secs < 0 {
        let d = -secs;
        if d < 60 {
            "刚刚".into()
        } else if d < 3600 {
            format!("已延迟 {} 分钟", d / 60)
        } else {
            format!("已延迟 {} 小时", d / 3600)
        }
    } else if secs < 60 {
        "不到 1 分钟".into()
    } else if secs < 3600 {
        format!("{} 分钟后", secs / 60)
    } else if dt.date() == n.date() {
        format!("今天 {}", dt.format("%H:%M"))
    } else if dt.date() == n.date() + Duration::days(1) {
        format!("明天 {}", dt.format("%H:%M"))
    } else {
        format!("{} {}", dt.format("%m-%d"), dt.format("%H:%M"))
    }
}

/// 番茄阶段。
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Phase {
    Focus,
    ShortBreak,
    LongBreak,
}

impl Phase {
    pub fn name(&self) -> &'static str {
        match self {
            Phase::Focus => "专注",
            Phase::ShortBreak => "短休息",
            Phase::LongBreak => "长休息",
        }
    }
    pub fn sub(&self) -> &'static str {
        match self {
            Phase::Focus => "保持专注，先做最重要的一件事",
            Phase::ShortBreak => "起身活动一下，让眼睛离开屏幕",
            Phase::LongBreak => "好好休息，恢复精力再继续",
        }
    }
    pub fn minutes(&self, s: &Settings) -> u32 {
        match self {
            Phase::Focus => s.focus_min,
            Phase::ShortBreak => s.short_break_min,
            Phase::LongBreak => s.long_break_min,
        }
    }
}

/// 计时器状态。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Pomodoro {
    pub phase: Phase,
    pub running: bool,
    /// 运行中时：结束时刻（伪时间戳）
    pub end_ts: Option<i64>,
    /// 暂停时：剩余秒数
    pub paused_remaining: i64,
    /// 当前循环内已完成的专注数
    pub cycle_done: u32,
    /// 累计完成的专注轮数（用于长休判断之外的总览）
    pub total_focus: u32,
}

impl Default for Pomodoro {
    fn default() -> Self {
        Self {
            phase: Phase::Focus,
            running: false,
            end_ts: None,
            paused_remaining: 25 * 60,
            cycle_done: 0,
            total_focus: 0,
        }
    }
}

impl Pomodoro {
    pub fn remaining(&self) -> i64 {
        match (self.running, self.end_ts) {
            (true, Some(e)) => (e - to_ts(now())).max(0),
            _ => self.paused_remaining.max(0),
        }
    }

    pub fn total_secs(&self, s: &Settings) -> i64 {
        self.phase.minutes(s) as i64 * 60
    }

    pub fn progress(&self, s: &Settings) -> f32 {
        let total = self.total_secs(s).max(1) as f32;
        let rem = self.remaining() as f32;
        (1.0 - rem / total).clamp(0.0, 1.0)
    }

    pub fn start(&mut self) {
        if !self.running {
            let rem = self.paused_remaining.max(1);
            self.end_ts = Some(to_ts(now()) + rem);
            self.running = true;
        }
    }

    pub fn pause(&mut self) {
        if self.running {
            self.paused_remaining = self.remaining();
            self.running = false;
            self.end_ts = None;
        }
    }

    pub fn reset(&mut self, s: &Settings) {
        self.running = false;
        self.end_ts = None;
        self.paused_remaining = self.phase.minutes(s) as i64 * 60;
    }

    pub fn set_phase(&mut self, p: Phase, s: &Settings, auto_run: bool) {
        self.phase = p;
        self.paused_remaining = p.minutes(s) as i64 * 60;
        self.running = false;
        self.end_ts = None;
        if auto_run {
            self.start();
        }
    }

    /// 推进时间。返回 (是否完成一个阶段, 新阶段)。
    pub fn tick(&mut self, s: &Settings) -> Option<(Phase, Phase)> {
        if !self.running {
            return None;
        }
        if self.remaining() > 0 {
            return None;
        }
        let from = self.phase;
        let next = match from {
            Phase::Focus => {
                self.cycle_done += 1;
                self.total_focus += 1;
                let every = s.long_break_every.max(1);
                if self.cycle_done % every == 0 {
                    self.cycle_done = 0;
                    Phase::LongBreak
                } else {
                    Phase::ShortBreak
                }
            }
            _ => Phase::Focus,
        };
        self.set_phase(next, s, s.auto_start_next);
        Some((from, next))
    }
}

/// 已完成的一段专注。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Session {
    pub ts: i64,
    pub secs: i64,
    pub title: String,
}

pub fn default_long_every() -> u32 {
    4
}
pub fn default_grace() -> u32 {
    60
}

/// 用户设置。
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Settings {
    #[serde(default = "s25")]
    pub focus_min: u32,
    #[serde(default = "s5")]
    pub short_break_min: u32,
    #[serde(default = "s15")]
    pub long_break_min: u32,
    #[serde(default = "default_long_every")]
    pub long_break_every: u32,
    #[serde(default)]
    pub auto_start_next: bool,
    #[serde(default = "default_true")]
    pub sound_enabled: bool,
    /// 空字符串表示内置提示音
    #[serde(default)]
    pub sound_path: String,
    #[serde(default = "default_repeat")]
    pub repeat_times: u32,
    /// 错过多少分钟内仍然补弹
    #[serde(default = "default_grace")]
    pub grace_min: u32,
    #[serde(default = "default_snooze")]
    pub default_snooze: u32,
    #[serde(default)]
    pub dark: bool,
    #[serde(default = "default_true")]
    pub close_to_tray: bool,
    #[serde(default)]
    pub notify_seen: u32,
    /// 天气城市名，用于解析坐标（空则按默认城市）
    #[serde(default = "default_city")]
    pub weather_city: String,
}

fn default_city() -> String {
    "北京".to_string()
}

fn s25() -> u32 {
    25
}
fn s5() -> u32 {
    5
}
fn s15() -> u32 {
    15
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            focus_min: 25,
            short_break_min: 5,
            long_break_min: 15,
            long_break_every: 4,
            auto_start_next: false,
            sound_enabled: true,
            sound_path: String::new(),
            repeat_times: 3,
            grace_min: 60,
            default_snooze: 5,
            dark: false,
            close_to_tray: true,
            notify_seen: 0,
            weather_city: "北京".to_string(),
        }
    }
}

/// 通知类型。
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum NotifyKind {
    Reminder,
    FocusEnd,
    BreakEnd,
}

/// 一条待弹出的强提醒。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Notify {
    pub id: String,
    pub title: String,
    pub body: String,
    pub kind: NotifyKind,
    pub fired_at: i64,
    /// 原计划触发时刻，用于计算延迟
    pub planned_at: i64,
    pub snooze_min: u32,
    pub repeat_sound: u32,
    pub sound: bool,
    pub sound_played: bool,
    /// 弹窗自动关闭秒数。0=需手动关闭；>0=弹出后 N 秒自动关闭。
    /// 用 `#[serde(default)]` 兼容旧存档。
    #[serde(default)]
    pub auto_close_sec: u32,
    pub sn: u64,
}

impl Notify {
    pub fn delay_min(&self) -> i64 {
        ((self.fired_at - self.planned_at) / 60).max(0)
    }
}

/// 定时关机 / 重启。
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum PowerKind {
    Shutdown,
    Restart,
}

impl PowerKind {
    pub fn name(self) -> &'static str {
        match self {
            PowerKind::Shutdown => "关机",
            PowerKind::Restart => "重启",
        }
    }

    /// 传给 Windows shutdown 命令的参数
    pub fn arg(self) -> &'static str {
        match self {
            PowerKind::Shutdown => "/s",
            PowerKind::Restart => "/r",
        }
    }
}

/// 一条已安排的电源任务。
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct PowerTask {
    pub kind: PowerKind,
    /// 触发时刻（本地墙钟时间的伪时间戳）
    pub at: i64,
}

/// 当前落盘数据结构版本。
/// v1 = 初始结构（settings/reminders/sessions/pomo/power）+ P0 新增 tasks。
/// 后续阶段引入 FocusRecord 时升为 v2，并在 store 中登记迁移步骤。
pub fn current_schema_version() -> u32 {
    1
}

/// 任务优先级。
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum TaskPriority {
    Low,
    Medium,
    High,
}

impl Default for TaskPriority {
    fn default() -> Self {
        TaskPriority::Medium
    }
}

impl TaskPriority {
    pub fn label(self) -> &'static str {
        match self {
            TaskPriority::Low => "低",
            TaskPriority::Medium => "中",
            TaskPriority::High => "高",
        }
    }

    /// 排序权重：高在前。
    pub fn rank(self) -> u32 {
        match self {
            TaskPriority::High => 0,
            TaskPriority::Medium => 1,
            TaskPriority::Low => 2,
        }
    }
}

/// 任务状态。
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum TaskStatus {
    Pending,
    InProgress,
    Completed,
    Archived,
}

impl Default for TaskStatus {
    fn default() -> Self {
        TaskStatus::Pending
    }
}

impl TaskStatus {
    pub fn label(self) -> &'static str {
        match self {
            TaskStatus::Pending => "待办",
            TaskStatus::InProgress => "进行中",
            TaskStatus::Completed => "已完成",
            TaskStatus::Archived => "已归档",
        }
    }
}

/// 一条任务（与提醒独立的数据模型）。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Task {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub priority: TaskPriority,
    #[serde(default)]
    pub status: TaskStatus,
    #[serde(default = "default_one")]
    pub estimated_pomodoros: u32,
    #[serde(default)]
    pub due_at: Option<i64>,
    #[serde(default)]
    pub created_at: i64,
    #[serde(default)]
    pub updated_at: i64,
    #[serde(default)]
    pub completed_at: Option<i64>,
}

fn default_one() -> u32 {
    1
}

impl Default for Task {
    fn default() -> Self {
        let t = to_ts(now());
        Self {
            id: String::new(),
            title: String::new(),
            description: String::new(),
            priority: TaskPriority::Medium,
            status: TaskStatus::Pending,
            estimated_pomodoros: 1,
            due_at: None,
            created_at: t,
            updated_at: t,
            completed_at: None,
        }
    }
}

impl Task {
    /// 新建任务：默认中优先级、预计 1 个番茄、状态待办（§5.3）。
    pub fn new(title: &str) -> Self {
        let mut t = Self::default();
        t.id = format!("t{}", now().and_utc().timestamp_millis());
        t.title = title.to_string();
        t
    }

    /// 切换状态并维护完成时间：进入已完成时记录，离开已完成时清除（§5.5）。
    pub fn set_status(&mut self, status: TaskStatus) {
        let t = to_ts(now());
        if status == TaskStatus::Completed && self.completed_at.is_none() {
            self.completed_at = Some(t);
        } else if status != TaskStatus::Completed {
            self.completed_at = None;
        }
        self.status = status;
        self.updated_at = t;
    }
}

/// 落盘结构。
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Persist {
    /// 无此字段的旧文件按当前版本载入（迁移框架见 store.rs）。
    #[serde(default = "current_schema_version")]
    pub schema_version: u32,
    pub settings: Settings,
    pub reminders: Vec<Reminder>,
    pub sessions: Vec<Session>,
    pub pomo: Pomodoro,
    /// 已安排的定时关机/重启；老数据没有这个字段时按 None 处理
    #[serde(default)]
    pub power: Option<PowerTask>,
    /// V2.0 P0 新增任务；老数据没有时为空。
    #[serde(default)]
    pub tasks: Vec<Task>,
}

impl Default for Persist {
    fn default() -> Self {
        Self {
            schema_version: current_schema_version(),
            settings: Settings::default(),
            reminders: Vec::new(),
            sessions: Vec::new(),
            pomo: Pomodoro::default(),
            power: None,
            tasks: Vec::new(),
        }
    }
}
