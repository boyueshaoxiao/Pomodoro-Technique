//! 界面层：主窗口四个页面、新建提醒抽屉、桌面强提醒窗口。
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use egui::{
    Align, Align2, Color32, FontId, Frame, Layout, Pos2, Rect, Response, RichText, Rounding, Sense,
    Stroke, Vec2,
};

use crate::core::{self, Core};
use crate::lunar;
use crate::model::*;
use crate::store;
use crate::theme::{self, Palette};
use crate::tray::{self, Tray};
use crate::weather::Kind;

const PAGES: [&str; 5] = ["计时", "提醒", "任务", "统计", "设置"];
pub const WIN_W: f32 = 1004.0;
pub const WIN_H: f32 = 660.0;
/// 主窗口标题：Win32 侧（圆角、最小化判断）靠它找窗口，必须与 `main.rs` 里的 `with_title` 一致
pub const MAIN_TITLE: &str = "番茄时钟";

#[derive(Clone, Debug, PartialEq)]
enum Act {
    ToggleReminder(usize, bool),
    DeleteReminder(usize),
    EditReminder(usize),
    NewReminder,
    SaveForm,
    CancelForm,
    PickSound,
    PomoStartPause,
    PomoSkip,
    PomoReset,
    Dismiss,
    Snooze,
    ClearSessions,
    OpenDataDir,
    // V2.0 P0 任务管理
    NewTask,
    SaveTask,
    CancelTask,
    DeleteTask(String),
    SetTaskStatus(String, TaskStatus),
}

/// 新建/编辑提醒的表单。
#[derive(Clone)]
pub struct Form {
    pub open: bool,
    pub edit: Option<usize>,
    pub title: String,
    pub note: String,
    pub kind: usize,
    pub week: [bool; 7],
    pub month_day: u32,
    pub interval: u32,
    pub y: i32,
    pub m: u32,
    pub d: u32,
    pub hh: u32,
    pub mm: u32,
    pub enabled: bool,
    pub sound: bool,
    pub repeat: u32,
    pub snooze: u32,
    /// 弹窗是否在指定秒数后自动关闭（false=需手动关闭）
    pub auto_close: bool,
    pub auto_close_sec: u32,
    pub err: String,
}

impl Form {
    fn blank(s: &Settings, now: chrono::NaiveDateTime) -> Self {
        let n = now + chrono::Duration::minutes(5);
        Self {
            open: true,
            edit: None,
            title: String::new(),
            note: String::new(),
            kind: 1,
            week: [true, true, true, true, true, false, false],
            month_day: 1,
            interval: 60,
            y: chrono::Datelike::year(&n),
            m: chrono::Datelike::month(&n),
            d: chrono::Datelike::day(&n),
            hh: chrono::Timelike::hour(&n),
            mm: chrono::Timelike::minute(&n),
            enabled: true,
            sound: true,
            repeat: 3,
            snooze: s.default_snooze,
            auto_close: false,
            auto_close_sec: 10,
            err: String::new(),
        }
    }

    fn from_reminder(r: &Reminder) -> Self {
        let a = r.anchor();
        let kind = match r.freq {
            Freq::Once => 0,
            Freq::Daily => 1,
            Freq::Weekdays => 2,
            Freq::Weekly(_) => 3,
            Freq::Monthly(_) => 4,
            Freq::Interval(_) => 5,
        };
        let mut week = [false; 7];
        if let Freq::Weekly(days) = &r.freq {
            for d in days {
                if (*d as usize) < 7 {
                    week[*d as usize] = true;
                }
            }
        }
        Self {
            open: true,
            edit: None,
            title: r.title.clone(),
            note: r.note.clone(),
            kind,
            week,
            month_day: match r.freq {
                Freq::Monthly(d) => d,
                _ => 1,
            },
            interval: match r.freq {
                Freq::Interval(n) => n,
                _ => 60,
            },
            y: chrono::Datelike::year(&a),
            m: chrono::Datelike::month(&a),
            d: chrono::Datelike::day(&a),
            hh: chrono::Timelike::hour(&a),
            mm: chrono::Timelike::minute(&a),
            enabled: r.enabled,
            sound: r.sound,
            repeat: r.repeat_sound,
            snooze: r.snooze_min,
            auto_close: r.auto_close_sec > 0,
            auto_close_sec: if r.auto_close_sec > 0 {
                r.auto_close_sec
            } else {
                10
            },
            err: String::new(),
        }
    }

    fn build(&self) -> Result<(String, Freq, String, String), String> {
        let title = self.title.trim().to_string();
        if title.is_empty() {
            return Err("请填写提醒内容".into());
        }
        let freq = match self.kind {
            0 => Freq::Once,
            1 => Freq::Daily,
            2 => Freq::Weekdays,
            3 => {
                let days: Vec<u32> = (0..7).filter(|i| self.week[*i]).map(|i| i as u32).collect();
                if days.is_empty() {
                    return Err("请至少选择一天".into());
                }
                Freq::Weekly(days)
            }
            4 => Freq::Monthly(self.month_day.clamp(1, 31)),
            _ => Freq::Interval(self.interval.clamp(1, 1440)),
        };
        let date = format!(
            "{:04}-{:02}-{:02}",
            self.y,
            self.m.clamp(1, 12),
            self.d.clamp(1, 31)
        );
        if chrono::NaiveDate::parse_from_str(&date, "%Y-%m-%d").is_err() {
            return Err("日期不合法".into());
        }
        let time = format!("{:02}:{:02}", self.hh.min(23), self.mm.min(59));
        Ok((title, freq, date, time))
    }
}

/// 新建任务表单（P0 不提供编辑入口）。
#[derive(Clone)]
struct TaskForm {
    open: bool,
    title: String,
    description: String,
    priority: TaskPriority,
    estimated: u32,
    has_due: bool,
    y: i32,
    m: u32,
    d: u32,
    hh: u32,
    mm: u32,
    err: String,
}

impl TaskForm {
    fn blank() -> Self {
        let n = now() + chrono::Duration::days(1);
        Self {
            open: true,
            title: String::new(),
            description: String::new(),
            priority: TaskPriority::Medium,
            estimated: 1,
            has_due: false,
            y: chrono::Datelike::year(&n),
            m: chrono::Datelike::month(&n),
            d: chrono::Datelike::day(&n),
            hh: 18,
            mm: 0,
            err: String::new(),
        }
    }

    /// 校验并返回 (标题, 描述, 优先级, 预计番茄, 截止时间戳)
    fn build(&self) -> Result<(String, String, TaskPriority, u32, Option<i64>), String> {
        let title = self.title.trim();
        if title.is_empty() {
            return Err("任务名称不能为空".into());
        }
        let estimated = self.estimated.max(1);
        let due_at = if self.has_due {
            let dt = chrono::NaiveDate::from_ymd_opt(self.y, self.m, self.d)
                .and_then(|d| d.and_hms_opt(self.hh.min(23), self.mm.min(59), 0))
                .ok_or_else(|| "截止日期或时间不合法".to_string())?;
            Some(to_ts(dt))
        } else {
            None
        };
        Ok((
            title.to_string(),
            self.description.trim().to_string(),
            self.priority,
            estimated,
            due_at,
        ))
    }
}

/// 托盘菜单动作。抽出来既给 `poll_tray` 用，也给调试钩子复用，
/// 保证"被验证的路径"和"真实点击的路径"是同一条。
#[derive(Clone, Copy, PartialEq, Debug)]
enum TrayAct {
    Show,
    Toggle,
    New,
    Quit,
}

/// 需要二次确认的破坏性操作。
#[derive(Clone, PartialEq, Debug)]
enum Confirm {
    ClearStats,
    Quit,
    /// 安排定时关机/重启
    Power,
    /// 删除任务（带任务名与 id）
    DeleteTask(String, String),
}

pub struct App {
    core: Arc<Core>,
    page: usize,
    pal: Palette,
    form: Form,
    tray: Option<Tray>,
    notify_vid: egui::ViewportId,
    notify_active: bool,
    tray_mode: bool,
    restore_pos: Option<Pos2>,
    /// 下一次重绘时补发一次 Focus：窗口从最小化/托盘恢复需要一帧，同帧 Focus 会被系统忽略
    focus_pending: bool,
    /// 调试钩子：延迟 2 秒后模拟一次托盘点击（验证"最小化后从托盘操作"的路径）
    dbg_tray: Option<TrayAct>,
    /// 托盘监听线程收来的动作队列。菜单事件必须在独立线程里阻塞接收：
    /// eframe 在窗口最小化/不可见且没有其它事件时会一直不调 update，事件留在通道里没人取，
    /// 表现就是"点了托盘菜单没反应"。
    tray_inbox: Arc<Mutex<VecDeque<TrayAct>>>,
    tray_listener: bool,
    /// 「收起到托盘」前的窗口矩形（物理像素）。监听线程据此在 UI 线程缺席时也能把窗口摆回来
    tray_geom: Arc<Mutex<Option<(i32, i32, i32, i32)>>>,
    screen: Vec2,
    /// 窗口初始适配用的缩放系数（小屏按比例整体缩小）
    zoom: f32,
    zoom_done: bool,
    /// 列表里已「上膛」待确认删除的提醒：(下标, 上膛时刻)
    del_armed: Option<(usize, f64)>,
    /// 当前弹出的二次确认
    confirm: Option<Confirm>,
    /// 天气卡片是否展开（点击标题栏天气块切换）
    weather_pop: bool,
    /// 标题栏天气块的位置，卡片据此定位
    weather_anchor: Option<Rect>,
    /// 天气卡片上一帧的矩形，用于判断点击是否在卡片外
    weather_pop_rect: Option<Rect>,
    /// 定时关机/重启：选中的动作与时间输入（"HH:MM"）
    power_kind: PowerKind,
    power_time: String,
    /// 等待二次确认的电源任务
    pending_power: Option<PowerTask>,
    /// 开机自启后首帧收起到托盘（避免开机弹窗打扰）
    boot_pending: bool,
    /// 开机自启开关（真相源是 HKCU Run 注册表，不写进 data.json）
    autostart: bool,
    /// 数据加载报告提示（迁移/损坏/版本超前），首帧显示一次
    boot_notice: Option<String>,
    boot_notice_shown: bool,
    /// 任务页：新建表单与关键词搜索
    task_form: TaskForm,
    task_query: String,
}

impl App {
    pub fn new(core: Arc<Core>, boot_notice: Option<String>) -> Self {
        let (pal, form) = {
            let st = core.lock();
            let p = if st.settings.dark {
                theme::dark()
            } else {
                theme::light()
            };
            (p, Form::blank(&st.settings, now()))
        };
        let mut form = form;
        form.open = false;
        // 调试钩子：直接打开新建提醒表单并跳到「提醒」页，核对日期/时间选择组件
        let dbg_form = std::env::var("POMODORO_DEBUG_FORM").is_ok();
        if dbg_form {
            form.open = true;
        }
        // 调试钩子：跳到任务页并打开新建任务表单（核对 P0 任务 UI）
        let dbg_task = std::env::var("POMODORO_DEBUG_TASK").is_ok();
        // 调试钩子（仅截图核对用，正常运行各分支均不命中）
        let dbg_page = std::env::var("POMODORO_DEBUG_PAGE")
            .ok()
            .and_then(|v| v.trim().parse().ok())
            .unwrap_or(0);
        let dbg_arm = std::env::var("POMODORO_DEBUG_ARM")
            .ok()
            .map(|_| (0usize, 1.0e9));
        let dbg_confirm = match std::env::var("POMODORO_DEBUG_CONFIRM").ok().as_deref() {
            Some("quit") => Some(Confirm::Quit),
            Some("clear") => Some(Confirm::ClearStats),
            Some("power") => Some(Confirm::Power),
            _ => None,
        };
        // 调试：用一条「远未来」的电源任务渲染「已安排」态；不设 dirty，不会落盘
        let dbg_power = std::env::var("POMODORO_DEBUG_POWER").is_ok();
        let dbg_pending = if dbg_confirm == Some(Confirm::Power) {
            Some(PowerTask {
                kind: PowerKind::Shutdown,
                at: to_ts(now()) + 2 * 3600,
            })
        } else {
            None
        };
        if dbg_power {
            core.lock().power = Some(PowerTask {
                kind: PowerKind::Restart,
                at: to_ts(now()) + 3600,
            });
        }
        if dbg_page != 0 || dbg_arm.is_some() || dbg_confirm.is_some() {
            eprintln!(
                "[debug] page={} arm={:?} confirm={:?}",
                dbg_page, dbg_arm, dbg_confirm
            );
        }
        // 调试钩子：直接弹一条假的提醒，用来核对卡片样式（正常运行不触发）
        if let Some(n) = debug_notify() {
            core.lock().push_notify(n);
        }
        // 调试钩子：一次造 N 条不同提醒，核对"多条向上堆叠 + 各自独立关闭"
        if let Ok(n) = std::env::var("POMODORO_DEBUG_NOTIFY_STACK") {
            if let Ok(cnt) = n.parse::<usize>() {
                for i in 0..cnt.min(8) {
                    let mut fake = debug_notify().unwrap_or_else(|| Notify {
                        id: "stack".into(),
                        title: String::new(),
                        body: String::new(),
                        kind: NotifyKind::Reminder,
                        fired_at: to_ts(now()),
                        planned_at: to_ts(now()),
                        snooze_min: 5,
                        repeat_sound: 0,
                        sound: false,
                        sound_played: true,
                        auto_close_sec: 0,
                        sn: 0,
                    });
                    fake.id = format!("debug-stack-{i}");
                    fake.title = format!("第 {} 轮专注结束", i + 1);
                    fake.body = format!("这是第 {} 条测试提醒，验证多条向上堆叠且不重叠。", i + 1);
                    fake.sn = i as u64 + 1;
                    core.lock().push_notify(fake);
                }
            }
        }
        let dbg_tray = match std::env::var("POMODORO_DEBUG_TRAY").ok().as_deref() {
            Some("show") => Some(TrayAct::Show),
            Some("toggle") => Some(TrayAct::Toggle),
            Some("new") => Some(TrayAct::New),
            Some("quit") => Some(TrayAct::Quit),
            _ => None,
        };
        let page = if dbg_task { 2 } else { dbg_page };
        Self {
            core,
            page,
            pal,
            form,
            tray: tray::init(),
            notify_vid: egui::ViewportId::from_hash_of("pomodoro-notify"),
            notify_active: false,
            tray_mode: false,
            restore_pos: None,
            focus_pending: false,
            dbg_tray,
            tray_inbox: Arc::new(Mutex::new(VecDeque::new())),
            tray_listener: false,
            tray_geom: Arc::new(Mutex::new(None)),
            screen: egui::vec2(1920.0, 1080.0),
            zoom: 1.0,
            zoom_done: false,
            del_armed: dbg_arm,
            confirm: dbg_confirm,
            weather_pop: std::env::var("POMODORO_DEBUG_WEATHER_POP")
                .map(|v| v.trim() == "1")
                .unwrap_or(false),
            weather_anchor: None,
            weather_pop_rect: None,
            pending_power: dbg_pending,
            boot_pending: core::launched_at_boot(),
            autostart: core::autostart_status().0,
            boot_notice,
            boot_notice_shown: false,
            task_form: {
                let mut f = TaskForm::blank();
                f.open = dbg_task;
                f
            },
            task_query: String::new(),
            power_kind: PowerKind::Shutdown,
            power_time: {
                let dt = now() + chrono::Duration::hours(1);
                format!("{}:00", dt.format("%H"))
            },
        }
    }

    fn sync_theme(&mut self, ctx: &egui::Context) {
        let dark = self.core.lock().settings.dark;
        let want = if dark { theme::dark() } else { theme::light() };
        if want.dark != self.pal.dark {
            self.pal = want;
            theme::apply(ctx, &self.pal);
        }
        // 窗口类背景刷跟 clear_color 保持一致：托盘唤起时 Windows 先擦的那一帧
        // 就不会是白色，消除"白边一闪"。（core 内部有缓存，颜色没变时零开销）
        let bg = self.pal.bg;
        core::set_window_bg(MAIN_TITLE, bg.r(), bg.g(), bg.b());
    }

    /// 托盘菜单监听线程：**必须独立于 UI 线程**。
    /// eframe 在窗口最小化/不可见、又没有其它事件时会一直不调用 `update`，
    /// 菜单事件就躺在 muda 的通道里没人取——点「显示主窗口」自然毫无反应。
    /// 这里用阻塞 `recv()` 常驻接收；收到后先在 Win32 层取消最小化（让窗口重新可见，
    /// 事件循环才会醒来），再把动作交给 UI 线程执行。UI 线程迟到也不会丢事件。
    fn spawn_tray_listener(&self, ctx: &egui::Context) {
        self.spawn_wake_listener(ctx);
        let Some(t) = &self.tray else { return };
        let ids = (
            t.show.id().clone(),
            t.toggle.id().clone(),
            t.new.id().clone(),
            t.quit.id().clone(),
        );
        let inbox = self.tray_inbox.clone();
        let geom = self.tray_geom.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || loop {
            let ev = match tray_icon::menu::MenuEvent::receiver().recv() {
                Ok(e) => e,
                Err(_) => break,
            };
            let act = if ev.id == ids.0 {
                TrayAct::Show
            } else if ev.id == ids.1 {
                TrayAct::Toggle
            } else if ev.id == ids.2 {
                TrayAct::New
            } else if ev.id == ids.3 {
                TrayAct::Quit
            } else {
                continue;
            };
            core::dbg_log(&format!(
                "[tray-listener] {:?} minimized={} rect={:?}",
                act,
                core::is_minimized(MAIN_TITLE),
                core::window_rect(MAIN_TITLE)
            ));
            // 最小化态下窗口不可见，UI 线程跑不起来 → 先在 Win32 层恢复可见
            if core::is_minimized(MAIN_TITLE) {
                core::unminimize_only(MAIN_TITLE);
            } else if let Ok(g) = geom.lock() {
                // 「收起到托盘」时窗口是屏幕外的 1×1，立刻摆回原位置保证零延迟。
                // 白闪问题不再靠"延迟等 UI 线程"回避（那会有 400ms 卡顿），
                // 而是由 sync_theme 把窗口类背景刷设成主题色：Windows 放大窗口时
                // 擦出的第一帧就是主题色，egui 随即覆盖，全程看不到白色。
                if let Some((x, y, w, h)) = *g {
                    core::place_window(MAIN_TITLE, x, y, w, h);
                }
            }
            if let Ok(mut q) = inbox.lock() {
                q.push_back(act);
            }
            ctx.request_repaint();
        });
    }

    /// 跨进程唤起线程：后启动的实例 SetEvent 一下，这里就把窗口显出来。
    /// 与托盘「显示主窗口」走同一条路径（含收起到托盘、被最小化两种状态）。
    fn spawn_wake_listener(&self, ctx: &egui::Context) {
        let handle = core::show_event_handle();
        if handle == 0 {
            return;
        }
        let inbox = self.tray_inbox.clone();
        let geom = self.tray_geom.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || unsafe {
            use windows_sys::Win32::Foundation::WAIT_OBJECT_0;
            use windows_sys::Win32::System::Threading::{WaitForSingleObject, INFINITE};
            loop {
                // 自动复位事件：每次收到即清空，下一次双击还能再唤起
                if WaitForSingleObject(handle as _, INFINITE) != WAIT_OBJECT_0 {
                    break;
                }
                core::dbg_log("[wake] 收到第二个实例的唤起请求");
                if core::is_minimized(MAIN_TITLE) {
                    core::unminimize_only(MAIN_TITLE);
                } else if let Ok(g) = geom.lock() {
                    // 同托盘监听：立刻摆回原位，白闪由主题色背景刷消除
                    if let Some((x, y, w, h)) = *g {
                        core::place_window(MAIN_TITLE, x, y, w, h);
                    }
                }
                if let Ok(mut q) = inbox.lock() {
                    q.push_back(TrayAct::Show);
                }
                ctx.request_repaint();
            }
        });
    }

    fn poll_tray(&mut self, ctx: &egui::Context) {
        if !self.tray_listener {
            self.tray_listener = true;
            self.spawn_tray_listener(ctx);
        }
        // 诊断：记下托盘图标在屏幕上的矩形，方便用真实鼠标点击复现（不点菜单项也能定位）
        if std::env::var_os("POMODORO_LOG").is_some() {
            use std::sync::atomic::{AtomicBool, Ordering};
            static LOGGED: AtomicBool = AtomicBool::new(false);
            if !LOGGED.swap(true, Ordering::Relaxed) {
                if let Some(r) = self.tray.as_ref().and_then(|t| t._icon.rect()) {
                    core::dbg_log(&format!(
                        "[tray] icon rect = pos({}, {}) size({}x{})",
                        r.position.x, r.position.y, r.size.width, r.size.height
                    ));
                }
            }
        }
        // 监听线程已把菜单事件排进队列；这里逐条执行（UI 线程可能迟到，但事件不会丢）
        let pending: Vec<TrayAct> = match self.tray_inbox.lock() {
            Ok(mut q) => q.drain(..).collect(),
            Err(_) => Vec::new(),
        };
        for a in pending {
            core::dbg_log(&format!(
                "[tray] handle {:?} (tray_mode={}, minimized={}, rect={:?})",
                a,
                self.tray_mode,
                core::is_minimized(MAIN_TITLE),
                core::window_rect(MAIN_TITLE)
            ));
            self.tray_action(ctx, a);
        }
        // 更新托盘菜单文案
        let running = self.core.lock().pomo.running;
        let want = if running {
            "暂停专注"
        } else {
            "开始专注"
        };
        if let Some(t) = &self.tray {
            if t.toggle.text() != want {
                t.toggle.set_text(want);
            }
        }
    }

    /// 首帧按显示器可用区域决定窗口缩放：小屏笔记本（含 125% 缩放）不再被切掉底部。
    fn adapt_window(&mut self, ctx: &egui::Context) {
        if self.zoom_done {
            return;
        }
        self.zoom_done = true;
        let ms = std::env::var("POMODORO_DEBUG_MONITOR")
            .ok()
            .and_then(|v| {
                let mut it = v.split('x');
                Some(egui::vec2(
                    it.next()?.trim().parse().ok()?,
                    it.next()?.trim().parse().ok()?,
                ))
            })
            .or_else(|| ctx.input(|i| i.viewport().monitor_size))
            .unwrap_or(egui::vec2(1920.0, 1080.0));
        // 预留宽度给窗口阴影、高度给任务栏
        let av_w = (ms.x - 32.0).max(640.0);
        let av_h = (ms.y - 88.0).max(480.0);
        let z = (av_w / WIN_W).min(av_h / WIN_H).clamp(0.72, 1.0);
        if z < 0.995 {
            self.zoom = z;
            ctx.set_zoom_factor(z);
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(
                WIN_W * z,
                WIN_H * z,
            )));
        }
    }

    /// 唤起主窗口。两种"看不见"的状态都要处理：
    /// 1) 收起到托盘（`tray_mode`，窗口被缩到 1×1 并移到屏幕外）；
    /// 2) 被系统最小化（Win+D、任务栏右键、Alt+空格→最小化），此时窗口尺寸与位置都还在，
    ///    只是处于最小化态——只发 Focus 是没用的，必须先 `Minimized(false)`。
    fn restore_window(&mut self, ctx: &egui::Context) {
        // 1) 被系统最小化时，egui 的 Visible/Focus 都唤不出来，必须先 SW_RESTORE
        let was_minimized = core::is_minimized(MAIN_TITLE);
        core::dbg_log(&format!(
            "[restore] enter minimized={} tray_mode={} rect={:?}",
            was_minimized,
            self.tray_mode,
            core::window_rect(MAIN_TITLE)
        ));
        if was_minimized {
            core::unminimize_window(MAIN_TITLE);
            // 同步告诉 egui，避免它继续按"最小化"对待这一帧
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        }
        // 2) 收起到托盘时窗口被缩成 1×1 并丢到屏幕外，尺寸和位置要显式还原
        if self.tray_mode {
            self.tray_mode = false;
            // 收起时把窗口从任务栏摘掉了，现在要让它重新出现（任务栏 + 托盘各一个图标是常态，
            // 用户报的是"收起后任务栏还留着一个"——那是收起时没摘干净，见 hide_to_tray）
            core::set_taskbar_visibility(MAIN_TITLE, true);
            let z = self.zoom;
            let pos = self.restore_pos.unwrap_or_else(|| {
                egui::pos2(
                    (self.screen.x - WIN_W * z) * 0.5,
                    (self.screen.y - WIN_H * z) * 0.5,
                )
            });
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(
                WIN_W * z,
                WIN_H * z,
            )));
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos));
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            // 监听线程已经用过这份矩形，清掉避免它继续插手窗口位置
            if let Ok(mut g) = self.tray_geom.lock() {
                *g = None;
            }
        }
        // 3) 提到最前并抢焦点放到下一帧：托盘模式下窗口此刻还是屏幕外的 1×1，
        //    这种窗口 Windows 不让它成为前台，必须先让 winit 把尺寸/位置应用完
        self.focus_pending = true;
        ctx.request_repaint();
        core::dbg_log(&format!(
            "[restore] 已发命令，安排下一帧提前台；当前 rect={:?}",
            core::window_rect(MAIN_TITLE)
        ));
    }

    /// 托盘菜单统一入口：**先唤起窗口，再执行动作**。
    /// 窗口可能处于两种"看不见"的状态——收起到托盘（1×1 且移到屏幕外）、或被系统最小化。
    /// 不先恢复的话，退出确认框、新建提醒抽屉都会画在看不见的窗口里，用户以为点了没反应。
    fn tray_action(&mut self, ctx: &egui::Context, a: TrayAct) {
        self.restore_window(ctx);
        match a {
            TrayAct::Show => {}
            TrayAct::Toggle => self.act(Act::PomoStartPause),
            TrayAct::New => self.act(Act::NewReminder),
            TrayAct::Quit => self.confirm = Some(Confirm::Quit),
        }
    }

    /// 收起到托盘：移到屏幕外并缩到 1x1，保证事件循环继续运行、提醒照常弹出。
    fn hide_to_tray(&mut self, ctx: &egui::Context) {
        // 从任务栏和 Alt+Tab 里摘掉窗口，只留托盘图标。
        // 必须在 UI 线程做：这里紧跟着发的 ViewportCommand 会由 winit 在同帧应用，
        // 若和监听线程的 place_window 抢顺序，样式可能被覆盖回去。
        core::set_taskbar_visibility(MAIN_TITLE, false);
        if let Some(r) = ctx.input(|i| i.viewport().outer_rect) {
            self.restore_pos = Some(r.min);
        }
        // 记下真实矩形：监听线程在 UI 线程缺席时靠它把窗口摆回来（物理像素，直接喂 SetWindowPos）
        if let Ok(mut g) = self.tray_geom.lock() {
            *g = core::window_rect(MAIN_TITLE);
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(1.0, 1.0)));
        ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(
            -30000.0, -30000.0,
        )));
        self.tray_mode = true;
    }

    fn act(&mut self, a: Act) {
        match a {
            Act::ToggleReminder(i, v) => {
                let mut st = self.core.lock();
                if let Some(r) = st.reminders.get_mut(i) {
                    r.enabled = v;
                    if v {
                        r.refresh_next(to_ts(now()));
                    }
                    st.dirty = true;
                }
            }
            Act::DeleteReminder(i) => {
                let mut st = self.core.lock();
                if i < st.reminders.len() {
                    let r = st.reminders.remove(i);
                    st.toast(format!("已删除「{}」", r.title));
                    st.dirty = true;
                }
            }
            Act::EditReminder(i) => {
                let st = self.core.lock();
                if let Some(r) = st.reminders.get(i) {
                    self.form = Form::from_reminder(r);
                    self.form.edit = Some(i);
                }
            }
            Act::NewReminder => {
                let st = self.core.lock();
                self.form = Form::blank(&st.settings, now());
                self.page = 1;
            }
            Act::CancelForm => {
                self.form.open = false;
            }
            Act::SaveForm => match self.form.build() {
                Ok((title, freq, date, time)) => {
                    let mut st = self.core.lock();
                    let edit = self.form.edit;
                    let enabled = self.form.enabled;
                    let sound = self.form.sound;
                    let repeat = self.form.repeat.max(1);
                    let snooze = self.form.snooze.max(1);
                    let note = self.form.note.clone();
                    let auto_close_sec = if self.form.auto_close {
                        self.form.auto_close_sec.clamp(3, 3600)
                    } else {
                        0
                    };
                    if let Some(i) = edit {
                        if let Some(r) = st.reminders.get_mut(i) {
                            r.title = title.clone();
                            r.note = note;
                            r.freq = freq;
                            r.date = date;
                            r.time = time;
                            r.enabled = enabled;
                            r.sound = sound;
                            r.repeat_sound = repeat;
                            r.snooze_min = snooze;
                            r.auto_close_sec = auto_close_sec;
                            if enabled {
                                r.refresh_next(to_ts(now()));
                            }
                        }
                        st.toast(format!("已更新「{}」", title));
                    } else {
                        let mut r = Reminder::new(&title, freq, date, time);
                        r.note = note;
                        r.enabled = enabled;
                        r.sound = sound;
                        r.repeat_sound = repeat;
                        r.snooze_min = snooze;
                        r.auto_close_sec = auto_close_sec;
                        st.reminders.insert(0, r);
                        st.toast(format!("已添加「{}」", title));
                    }
                    st.dirty = true;
                    drop(st);
                    self.form.open = false;
                }
                Err(e) => self.form.err = e,
            },
            Act::PomoStartPause => {
                let mut st = self.core.lock();
                if st.pomo.running {
                    st.pomo.pause();
                } else {
                    st.pomo.start();
                }
                st.dirty = true;
            }
            Act::PomoSkip => {
                let mut st = self.core.lock();
                let s = st.settings.clone();
                // 提前结束也要如实记账：按实际已专注的时长写入，不足 1 分钟不计
                if st.pomo.phase == Phase::Focus {
                    let used = st.pomo.total_secs(&s) - st.pomo.remaining();
                    if used >= 60 {
                        st.sessions.push(Session {
                            ts: to_ts(now()),
                            secs: used,
                            title: "专注（提前结束）".to_string(),
                        });
                        if st.sessions.len() > 500 {
                            let cut = st.sessions.len() - 500;
                            st.sessions.drain(0..cut);
                        }
                    }
                }
                let next = match st.pomo.phase {
                    Phase::Focus => Phase::ShortBreak,
                    _ => Phase::Focus,
                };
                st.pomo.set_phase(next, &s, false);
                st.dirty = true;
            }
            Act::PomoReset => {
                let mut st = self.core.lock();
                let s = st.settings.clone();
                st.pomo.reset(&s);
                st.dirty = true;
            }
            Act::Dismiss => {
                self.core.lock().dismiss_current();
                core::stop_sound();
                self.core.repaint();
            }
            Act::Snooze => {
                self.core.lock().snooze_current();
                core::stop_sound();
                self.core.repaint();
            }
            Act::ClearSessions => {
                self.confirm = Some(Confirm::ClearStats);
            }
            Act::OpenDataDir => {
                let dir = store::data_dir();
                #[cfg(windows)]
                {
                    let _ = std::process::Command::new("explorer").arg(dir).spawn();
                }
            }
            // V2.0 P0 任务管理
            Act::NewTask => {
                self.task_form = TaskForm::blank();
            }
            Act::CancelTask => {
                self.task_form.open = false;
            }
            Act::SaveTask => match self.task_form.build() {
                Ok((title, desc, priority, estimated, due_at)) => {
                    let mut st = self.core.lock();
                    st.add_task(&title, &desc, priority, estimated, due_at);
                    st.toast(format!("已添加任务「{}」", title));
                    drop(st);
                    self.task_form.open = false;
                }
                Err(e) => self.task_form.err = e,
            },
            Act::DeleteTask(id) => {
                let mut st = self.core.lock();
                if st.delete_task(&id) {
                    st.toast("任务已删除");
                }
            }
            Act::SetTaskStatus(id, status) => {
                let mut st = self.core.lock();
                if st.set_task_status(&id, status) {
                    st.toast(format!("任务状态已改为「{}」", status.label()));
                }
            }
            Act::PickSound => {}
        }
    }

    // ============================ 强提醒窗口 ============================

    fn notify_pass(&mut self, ctx: &egui::Context) {
        let core = self.core.clone();
        let vid = self.notify_vid;
        let w = NOTIFY_W;
        // 待显示提醒数决定窗口高度：底部贴任务栏不动，新提醒往上堆叠。
        let total = {
            let st = self.core.lock();
            usize::from(st.current.is_some()) + st.queue.len()
        };
        // 屏幕顶部留 120 逻辑像素，避免条数过多时窗口顶出屏幕。
        // 超出的提醒留在队列里，关掉前面的会补上来，不丢。
        let mon_h = ctx
            .input(|i| i.viewport().monitor_size)
            .map(|m| m.y)
            .unwrap_or(1080.0);
        let max_visible = ((mon_h - 120.0) / (NOTIFY_H2 + NOTIFY_GAP))
            .floor()
            .clamp(1.0, 8.0) as usize;
        let count = total.min(max_visible);
        let h = notify_window_height(count);
        let builder = egui::ViewportBuilder::default()
            .with_title("番茄时钟 · 提醒")
            .with_inner_size([w, h])
            .with_position(egui::pos2(-30000.0, -30000.0))
            .with_decorations(false)
            .with_resizable(false)
            .with_taskbar(false)
            .with_always_on_top();
        // 始终注册子窗口：平时移到屏幕外，有提醒时挪出来。
        // 这样窗口的生命周期稳定，点击与关闭都不会丢事件。
        ctx.show_viewport_deferred(vid, builder, move |c, _class| {
            draw_notify(c, &core, w, h, count);
        });
        let active = count > 0;
        if active && !self.notify_active {
            ctx.send_viewport_cmd_to(vid, egui::ViewportCommand::Focus);
        }
        self.notify_active = active;

        // 圆角：条数变化会导致窗口高度变化，必须按新高度重裁一次区域，
        // 否则旧区域的圆角/裁剪边缘会对不上，露出直角或点击区域错位。
        static LAST_ROUNDED: std::sync::atomic::AtomicU64 =
            std::sync::atomic::AtomicU64::new(u64::MAX);
        let key = (((count as u64) & 0xffff) << 32) | ((h as u64) & 0xffff);
        if LAST_ROUNDED.load(std::sync::atomic::Ordering::Relaxed) != key {
            let dpi_r = (12.0 * ctx.pixels_per_point()).round() as i32;
            if core::round_window_region("番茄时钟 · 提醒", dpi_r)
                || core::round_corners("番茄时钟 · 提醒")
            {
                LAST_ROUNDED.store(key, std::sync::atomic::Ordering::Relaxed);
            }
        }
    }
}

impl eframe::App for App {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        let c = self.pal.bg;
        [
            c.r() as f32 / 255.0,
            c.g() as f32 / 255.0,
            c.b() as f32 / 255.0,
            1.0,
        ]
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // 心跳：确认最小化/收起状态下事件循环是否仍在跑（只在 POMODORO_LOG 打开时写，每秒一行）
        if std::env::var_os("POMODORO_LOG").is_some() {
            use std::sync::atomic::{AtomicU64, Ordering};
            static LAST: AtomicU64 = AtomicU64::new(0);
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            if LAST.swap(now, Ordering::Relaxed) != now {
                core::dbg_log(&format!(
                    "[beat] minimized={} tray_mode={} rect={:?}",
                    core::is_minimized(MAIN_TITLE),
                    self.tray_mode,
                    core::window_rect(MAIN_TITLE)
                ));
            }
        }
        // 上一帧安排的唤醒：等 winit 把「取消最小化 / 恢复尺寸」应用完，这一帧再把窗口抢到最前
        if self.focus_pending {
            self.focus_pending = false;
            let ok = core::bring_to_front(MAIN_TITLE);
            core::dbg_log(&format!(
                "[focus] bring_to_front={} rect={:?} minimized={}",
                ok,
                core::window_rect(MAIN_TITLE),
                core::is_minimized(MAIN_TITLE)
            ));
            if !ok {
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
        }
        self.sync_theme(ctx);
        self.screen = ctx
            .input(|i| i.viewport().monitor_size)
            .unwrap_or(egui::vec2(1920.0, 1080.0));
        self.adapt_window(ctx);
        // 开机自启：等窗口创建并发过首帧尺寸命令后再收起到托盘，避免开机弹窗打扰。
        // 延后到 time>0.2 是为了让 winit 先应用 InnerSize，否则 hide_to_tray 记下的 outer_rect 可能是 0。
        if self.boot_pending && ctx.input(|i| i.time) > 0.2 {
            self.boot_pending = false;
            self.hide_to_tray(ctx);
            core::dbg_log("[boot] 开机自启，已收起到托盘");
        }
        self.poll_tray(ctx);
        // 调试钩子：延迟 2 秒模拟一次托盘点击，给外部脚本留出"先把窗口最小化"的时间
        if let Some(a) = self.dbg_tray {
            if ctx.input(|i| i.time) > 2.0 {
                self.dbg_tray = None;
                self.tray_action(ctx, a);
            }
        }
        self.notify_pass(ctx);

        // 主窗口圆角：窗口创建后设一次，窗口尺寸变化（拖拽缩放）时重设
        {
            use std::sync::atomic::{AtomicU64, Ordering};
            static MAIN_RGN: AtomicU64 = AtomicU64::new(0);
            let sz = ctx.screen_rect().size();
            let key = ((sz.x.round() as u64) << 32) | (sz.y.round() as u64 & 0xffff_ffff);
            if MAIN_RGN.load(Ordering::Relaxed) != key {
                let dpi_r = (12.0 * ctx.pixels_per_point()).round() as i32;
                if core::round_window_region(MAIN_TITLE, dpi_r) || core::round_corners(MAIN_TITLE) {
                    MAIN_RGN.store(key, Ordering::Relaxed);
                }
            }
        }

        if ctx.input(|i| i.viewport().close_requested()) {
            let quitting = self.core.quit.load(std::sync::atomic::Ordering::Relaxed);
            if quitting {
                // 已确认退出：放行前再存一次，确保提醒与设置落到磁盘
                self.core.save_now();
            } else {
                let to_tray = self.core.lock().settings.close_to_tray;
                if to_tray && !self.tray_mode {
                    ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                    self.hide_to_tray(ctx);
                    return;
                }
                // 真退出会让所有提醒失效，先确认一次，避免手滑关掉
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.confirm = Some(Confirm::Quit);
            }
        }

        if self.tray_mode {
            // 托盘模式下窗口只有 1x1，不绘制界面
            return;
        }

        let p = self.pal;
        let bar = Frame::none()
            .fill(p.bg)
            .inner_margin(egui::Margin::symmetric(14.0, 0.0));
        egui::TopBottomPanel::top("titlebar")
            .exact_height(48.0)
            .frame(bar)
            .show(ctx, |ui| self.title_bar(ui));
        let rail = Frame::none()
            .fill(p.rail)
            .inner_margin(egui::Margin::symmetric(10.0, 12.0));
        egui::SidePanel::left("rail")
            .exact_width(92.0)
            .resizable(false)
            .frame(rail)
            .show(ctx, |ui| self.rail(ui));
        egui::CentralPanel::default()
            .frame(Frame::none().fill(p.bg).inner_margin(egui::Margin {
                left: 18.0,
                right: 18.0,
                top: 4.0,
                bottom: 16.0,
            }))
            .show(ctx, |ui| match self.page {
                0 => self.page_timer(ui),
                1 => self.page_reminders(ui),
                2 => self.page_tasks(ui),
                3 => self.page_stats(ui),
                _ => self.page_settings(ui),
            });

        if self.form.open {
            self.weather_pop = false;
        } else {
            self.weather_popup(ctx);
        }

        if self.form.open || self.task_form.open {
            let veil = if p.dark {
                Color32::from_rgba_unmultiplied(0, 0, 0, 110)
            } else {
                Color32::from_rgba_unmultiplied(28, 34, 31, 38)
            };
            let sr = ctx.screen_rect();
            ctx.layer_painter(egui::LayerId::new(
                egui::Order::Middle,
                egui::Id::new("sheet-veil"),
            ))
            .rect_filled(sr, Rounding::ZERO, veil);
        }
        // 数据加载报告：首个可见帧提示一次（迁移/损坏/版本超前）
        if !self.boot_notice_shown {
            if let Some(msg) = self.boot_notice.take() {
                self.core.lock().toast(msg);
                self.boot_notice_shown = true;
            }
        }
        // 提醒表单与任务表单互斥：同一时刻只开一个
        if self.task_form.open {
            self.task_form_sheet(ctx);
        } else {
            self.sheet(ctx);
        }
        self.toast(ctx);
        self.confirm_layer(ctx);
        self.resize_edges(ctx);
        let sr = ctx.screen_rect();
        ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::new("win-border"),
        ))
        .rect_stroke(sr.shrink(0.5), Rounding::ZERO, Stroke::new(1.0f32, p.line));
    }
}

// ============================ 组件 ============================

impl App {
    fn title_bar(&mut self, ui: &mut egui::Ui) {
        let p = self.pal;
        ui.horizontal_centered(|ui| {
            ui.add_space(2.0);
            let (dot, _) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), Sense::hover());
            ui.painter().circle_filled(dot.center(), 8.0, p.accent);
            ui.painter().circle_filled(
                egui::pos2(dot.center().x - 2.0, dot.center().y - 2.5),
                3.2,
                Color32::from_rgba_unmultiplied(255, 255, 255, 130),
            );
            ui.add_space(6.0);
            ui.label(RichText::new("番茄时钟").size(15.0).color(p.text).strong());
            ui.add_space(10.0);
            ui.label(RichText::new(date_text()).size(12.0).color(p.faint));
            let lunar = lunar::label(now().date());
            if !lunar.is_empty() {
                ui.add_space(8.0);
                ui.label(RichText::new(lunar).size(11.5).color(p.faint));
            }

            // 当日天气：右对齐排在窗口按钮左侧，中间留白仍可拖动窗口
            let v = weather_view(&self.core);
            let lay = weather_measure(ui, &v);
            let free = (ui.available_width() - 96.0 - lay.w - 10.0).max(12.0);
            let (drag, resp) =
                ui.allocate_exact_size(egui::vec2(free, 30.0), Sense::click_and_drag());
            if resp.drag_started() {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }
            let _ = drag;

            let wresp = weather_paint(ui, &p, &v, &lay, self.weather_pop);
            self.weather_anchor = Some(wresp.rect);
            if wresp.clicked() {
                self.weather_pop = !self.weather_pop;
            }
            ui.add_space(12.0);

            let (mr, mresp) = ui.allocate_exact_size(egui::vec2(34.0, 28.0), Sense::click());
            if mresp.hovered() {
                ui.painter()
                    .rect_filled(mr, Rounding::same(8.0f32), p.inset);
            }
            let mc = mr.center();
            ui.painter().line_segment(
                [egui::pos2(mc.x - 5.0, mc.y), egui::pos2(mc.x + 5.0, mc.y)],
                Stroke::new(1.4f32, p.sub),
            );
            if mresp.clicked() {
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::Minimized(true));
            }

            let (cr, cresp) = ui.allocate_exact_size(egui::vec2(34.0, 28.0), Sense::click());
            if cresp.hovered() {
                ui.painter()
                    .rect_filled(cr, Rounding::same(8.0f32), p.accent_soft);
            }
            let cc = cr.center();
            let xc = if cresp.hovered() { p.accent } else { p.sub };
            ui.painter().line_segment(
                [
                    egui::pos2(cc.x - 4.5, cc.y - 4.5),
                    egui::pos2(cc.x + 4.5, cc.y + 4.5),
                ],
                Stroke::new(1.4f32, xc),
            );
            ui.painter().line_segment(
                [
                    egui::pos2(cc.x + 4.5, cc.y - 4.5),
                    egui::pos2(cc.x - 4.5, cc.y + 4.5),
                ],
                Stroke::new(1.4f32, xc),
            );
            if cresp.clicked() {
                let to_tray = self.core.lock().settings.close_to_tray;
                if to_tray {
                    self.hide_to_tray(ui.ctx());
                } else {
                    self.core
                        .quit
                        .store(true, std::sync::atomic::Ordering::Relaxed);
                    self.core.save_now();
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        });
    }

    fn rail(&mut self, ui: &mut egui::Ui) {
        let p = self.pal;
        ui.vertical_centered(|ui| {
            ui.add_space(2.0);
            for (i, name) in PAGES.iter().enumerate() {
                let active = self.page == i;
                let size = egui::vec2(70.0, 52.0);
                let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
                if active {
                    ui.painter()
                        .rect_filled(rect, Rounding::same(12.0f32), p.accent_soft);
                } else if resp.hovered() {
                    ui.painter()
                        .rect_filled(rect, Rounding::same(12.0f32), p.inset);
                }
                let color = if active { p.accent } else { p.sub };
                ui.painter().text(
                    egui::pos2(rect.center().x, rect.center().y - 5.0),
                    Align2::CENTER_CENTER,
                    *name,
                    FontId::proportional(13.5),
                    color,
                );
                let dot_color = if active { p.accent } else { p.track };
                ui.painter().circle_filled(
                    egui::pos2(rect.center().x, rect.center().y + 12.0),
                    2.4,
                    dot_color,
                );
                if resp.clicked() {
                    self.page = i;
                }
                ui.add_space(4.0);
            }
        });

        // 底部：今日专注数
        let p = self.pal;
        let count = self.core.lock().today_focus_count();
        let rect = ui.available_rect_before_wrap();
        if rect.height() > 70.0 {
            let y = rect.bottom() - 58.0;
            let center = egui::pos2(rect.center().x, y);
            ui.painter().text(
                center,
                Align2::CENTER_CENTER,
                format!("{}", count),
                FontId::proportional(22.0),
                p.accent,
            );
            ui.painter().text(
                egui::pos2(center.x, y + 21.0),
                Align2::CENTER_CENTER,
                "今日轮数".to_string(),
                FontId::proportional(11.0),
                p.faint,
            );
        }
    }
}

fn h2(ui: &mut egui::Ui, p: &Palette, text: &str) {
    ui.label(RichText::new(text).size(15.5).color(p.text).strong());
}

fn hr(ui: &mut egui::Ui, p: &Palette) {
    let (r, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(r, Rounding::ZERO, p.line);
}

/// "HH:MM" → 下一个该时刻的伪时间戳；若今天已过则顺延到明天。
fn next_at(text: &str) -> Option<i64> {
    let (h, m) = text.split_once(':')?;
    let h: u32 = h.trim().parse().ok()?;
    let m: u32 = m.trim().parse().ok()?;
    if h > 23 || m > 59 {
        return None;
    }
    let now_dt = now();
    let mut target = now_dt.date().and_hms_opt(h, m, 0)?;
    if target <= now_dt {
        target += chrono::Duration::days(1);
    }
    Some(to_ts(target))
}

fn chip(ui: &mut egui::Ui, _p: &Palette, text: &str, color: Color32, soft: Color32) -> Response {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), FontId::proportional(12.0), color);
    let pad = egui::vec2(9.0, 4.0);
    let size = galley.size() + pad * 2.0;
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(rect, Rounding::same(7.0f32), soft);
    ui.painter().galley(rect.min + pad, galley, color);
    resp
}

struct BtnStyle {
    fill: Color32,
    text: Color32,
    border: Option<Color32>,
}

fn button(ui: &mut egui::Ui, p: &Palette, label: &str, st: BtnStyle, w: f32) -> Response {
    let galley =
        ui.painter()
            .layout_no_wrap(label.to_string(), FontId::proportional(13.5), st.text);
    let h = 40.0;
    let width = w.max(galley.size().x + 34.0);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, h), Sense::click());
    let mut fill = st.fill;
    if resp.hovered() {
        fill = if p.dark {
            fill.gamma_multiply(1.18)
        } else {
            fill.gamma_multiply(0.95)
        };
    }
    ui.painter()
        .rect_filled(rect, Rounding::same(10.0f32), fill);
    if let Some(b) = st.border {
        ui.painter()
            .rect_stroke(rect, Rounding::same(10.0f32), Stroke::new(1.0f32, b));
    }
    ui.painter()
        .galley(rect.center() - galley.size() * 0.5, galley, st.text);
    resp
}

fn primary(ui: &mut egui::Ui, p: &Palette, label: &str, w: f32) -> Response {
    button(
        ui,
        p,
        label,
        BtnStyle {
            fill: p.accent,
            text: Color32::WHITE,
            border: None,
        },
        w,
    )
}

fn ghost(ui: &mut egui::Ui, p: &Palette, label: &str, w: f32) -> Response {
    button(
        ui,
        p,
        label,
        BtnStyle {
            fill: p.inset,
            text: p.text,
            border: Some(p.line),
        },
        w,
    )
}

fn toggle(ui: &mut egui::Ui, p: &Palette, on: &mut bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(42.0, 24.0), Sense::click());
    let track = if *on { p.accent } else { p.track };
    ui.painter()
        .rect_filled(rect, Rounding::same(12.0f32), track);
    let knob_x = if *on {
        rect.right() - 12.0
    } else {
        rect.left() + 12.0
    };
    ui.painter()
        .circle_filled(egui::pos2(knob_x, rect.center().y), 9.0, Color32::WHITE);
    if resp.clicked() {
        *on = !*on;
        return true;
    }
    false
}

fn arc(painter: &egui::Painter, center: Pos2, r: f32, w: f32, from: f32, to: f32, color: Color32) {
    if (to - from).abs() < 0.001 {
        return;
    }
    let n = 120;
    let pts: Vec<Pos2> = (0..=n)
        .map(|i| {
            let f = from + (to - from) * i as f32 / n as f32;
            let a = -std::f32::consts::FRAC_PI_2 + f * std::f32::consts::TAU;
            egui::pos2(center.x + r * a.cos(), center.y + r * a.sin())
        })
        .collect();
    painter.add(egui::Shape::line(pts, Stroke::new(w, color)));
}

fn fmt_secs(s: i64) -> String {
    let s = s.max(0);
    format!("{:02}:{:02}", s / 60, s % 60)
}

// ============================ 页面：计时 ============================

impl App {
    fn page_timer(&mut self, ui: &mut egui::Ui) {
        let p = self.pal;
        let avail = ui.available_size();
        let right_w = 292.0;
        let left_w = (avail.x - right_w - 16.0).max(340.0);

        let (phase, remaining, total, running, cycle_done, total_focus) = {
            let st = self.core.lock();
            (
                st.pomo.phase,
                st.pomo.remaining(),
                st.pomo.total_secs(&st.settings),
                st.pomo.running,
                st.pomo.cycle_done,
                st.pomo.total_focus,
            )
        };
        let theme_color = if phase == Phase::Focus {
            p.accent
        } else {
            p.green
        };
        let theme_soft = if phase == Phase::Focus {
            p.accent_soft
        } else {
            p.green_soft
        };

        ui.horizontal_top(|ui| {
            ui.allocate_ui_with_layout(
                egui::vec2(left_w, avail.y),
                Layout::top_down(Align::Center),
                |ui| {
                    theme::card_frame(&p).show(ui, |ui| {
                        ui.set_width(left_w - 32.0);
                        let fill_h = ui.available_height();
                        ui.set_min_height(fill_h);
                        ui.horizontal(|ui| {
                            chip(ui, &p, phase.name(), theme_color, theme_soft);
                            ui.add_space(2.0);
                            ui.label(RichText::new(phase.sub()).size(12.5).color(p.sub));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(
                                    RichText::new(format!(
                                        "第 {} 轮 / 已完成 {}",
                                        cycle_done + 1,
                                        total_focus
                                    ))
                                    .size(11.5)
                                    .color(p.faint),
                                );
                            });
                        });
                        let rest = ui.available_height() - 326.0;
                        if rest > 0.0 {
                            ui.add_space(rest * 0.42);
                        }

                        let side = 268.0f32;
                        let (full, _) = ui.allocate_exact_size(
                            egui::vec2(ui.available_width(), side),
                            Sense::hover(),
                        );
                        let center = egui::pos2(full.center().x, full.center().y);
                        let radius = side * 0.5 - 20.0;
                        ui.painter().circle_filled(center, radius + 2.0, p.inset);
                        arc(ui.painter(), center, radius, 16.0, 0.0, 1.0, p.track);
                        let prog = if total > 0 {
                            1.0 - (remaining as f32 / total as f32)
                        } else {
                            0.0
                        };
                        arc(
                            ui.painter(),
                            center,
                            radius,
                            16.0,
                            0.0,
                            prog.clamp(0.0, 1.0),
                            theme_color,
                        );

                        ui.painter().text(
                            egui::pos2(center.x, center.y - 6.0),
                            Align2::CENTER_CENTER,
                            fmt_secs(remaining),
                            FontId::proportional(52.0),
                            p.text,
                        );
                        ui.painter().text(
                            egui::pos2(center.x, center.y + 34.0),
                            Align2::CENTER_CENTER,
                            if running { "进行中" } else { "已暂停" },
                            FontId::proportional(12.5),
                            if running { theme_color } else { p.faint },
                        );

                        ui.add_space(14.0);
                        ui.with_layout(Layout::top_down(Align::Center), |ui| {
                            ui.horizontal(|ui| {
                                let total_w = 128.0 + 88.0 + 88.0 + 16.0;
                                let free = (ui.available_width() - total_w).max(0.0);
                                ui.add_space(free * 0.5);
                                let label = if running { "暂停" } else { "开始专注" };
                                if primary(ui, &p, label, 128.0).clicked() {
                                    self.act(Act::PomoStartPause);
                                }
                                ui.add_space(8.0);
                                if ghost(ui, &p, "跳过", 88.0).clicked() {
                                    self.act(Act::PomoSkip);
                                }
                                ui.add_space(8.0);
                                if ghost(ui, &p, "重置", 88.0).clicked() {
                                    self.act(Act::PomoReset);
                                }
                            });
                        });
                        ui.add_space(4.0);
                    });
                },
            );

            ui.add_space(14.0);

            ui.allocate_ui_with_layout(
                egui::vec2(right_w, avail.y),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.set_width(right_w);

                    // 今日概览
                    theme::card_frame(&p).show(ui, |ui| {
                        ui.set_width(right_w - 32.0);
                        h2(ui, &p, "今日概览");
                        ui.add_space(8.0);
                        let (cnt, mins) = {
                            let st = self.core.lock();
                            (st.today_focus_count(), st.today_focus_minutes())
                        };
                        ui.horizontal(|ui| {
                            stat_block(ui, &p, &format!("{}", cnt), "完成轮数", p.accent);
                            ui.add_space(18.0);
                            stat_block(ui, &p, &format!("{}", mins), "专注分钟", p.green);
                        });
                        ui.add_space(4.0);
                        // 循环进度跟随设置里的「长休息间隔」，不再写死 4
                        let (cycle_done, every) = {
                            let st = self.core.lock();
                            (st.pomo.cycle_done, st.settings.long_break_every.max(1))
                        };
                        let (r, _) = ui.allocate_exact_size(
                            egui::vec2(ui.available_width(), 4.0),
                            Sense::hover(),
                        );
                        ui.painter().rect_filled(r, Rounding::same(2.0f32), p.track);
                        let ratio = (cycle_done as f32 / every as f32).clamp(0.0, 1.0);
                        ui.painter().rect_filled(
                            Rect::from_min_size(r.min, egui::vec2(r.width() * ratio, 4.0)),
                            Rounding::same(2.0f32),
                            p.accent,
                        );
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(format!(
                                "本轮循环 {}/{} · 距长休息还差 {} 轮",
                                cycle_done.min(every),
                                every,
                                every.saturating_sub(cycle_done)
                            ))
                            .size(11.5)
                            .color(p.faint),
                        );
                    });

                    ui.add_space(12.0);

                    // 即将提醒
                    theme::card_frame(&p).show(ui, |ui| {
                        ui.set_width(right_w - 32.0);

                        ui.horizontal(|ui| {
                            h2(ui, &p, "即将提醒");
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if button(
                                    ui,
                                    &p,
                                    "全部",
                                    BtnStyle {
                                        fill: p.inset,
                                        text: p.sub,
                                        border: None,
                                    },
                                    44.0,
                                )
                                .clicked()
                                {
                                    self.page = 1;
                                }
                            });
                        });
                        ui.add_space(6.0);
                        let mut items: Vec<(String, String, bool)> = {
                            let st = self.core.lock();
                            let mut v: Vec<(i64, String, String, bool)> = st
                                .reminders
                                .iter()
                                .filter(|r| r.enabled && r.next_fire.is_some())
                                .map(|r| {
                                    (
                                        r.next_fire.unwrap_or(i64::MAX),
                                        r.title.clone(),
                                        r.next_text(),
                                        true,
                                    )
                                })
                                .collect();
                            v.sort_by_key(|x| x.0);
                            v.into_iter().take(3).map(|x| (x.1, x.2, x.3)).collect()
                        };
                        if items.is_empty() {
                            ui.label(
                                RichText::new("暂无启用的提醒，点击左侧「提醒」新建")
                                    .size(12.0)
                                    .color(p.faint),
                            );
                        }
                        for (title, next, _) in items.drain(..) {
                            upcoming_row(ui, &p, &title, &next, theme_color);
                        }
                    });

                    ui.add_space(12.0);

                    // 小贴士
                    theme::card_frame(&p).show(ui, |ui| {
                        ui.set_width(right_w - 32.0);
                        if ui.available_height() > 90.0 {
                            let fh = ui.available_height();
                            ui.set_min_height(fh);
                        }
                        h2(ui, &p, "小贴士");
                        ui.add_space(6.0);
                        ui.spacing_mut().item_spacing.y = 7.0;
                        for t in [
                            "关闭窗口会收起到托盘，提醒照常弹出",
                            "提醒弹窗不会自动消失，需手动确认",
                            "错过的提醒在时限内仍会补弹",
                            "托盘菜单可显示窗口 / 开始暂停 / 退出",
                        ] {
                            ui.horizontal(|ui| {
                                let (d, _) =
                                    ui.allocate_exact_size(egui::vec2(5.0, 5.0), Sense::hover());
                                ui.painter().circle_filled(d.center(), 2.4, p.track);
                                ui.add_space(2.0);
                                ui.label(RichText::new(t).size(11.5).color(p.sub));
                            });
                        }
                    });
                },
            );
        });
    }

    // ============================ 页面：提醒 ============================

    /// V2.0 任务页（P0：列表 + 搜索 + 状态切换 + 删除确认 + 新建；编辑/筛选留待下迭代）
    fn page_tasks(&mut self, ui: &mut egui::Ui) {
        let p = self.pal;
        ui.horizontal(|ui| {
            h2(ui, &p, "任务");
            ui.add_space(6.0);
            let n = self.core.lock().tasks.len();
            chip(ui, &p, &format!("{} 条", n), p.sub, p.inset);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if !self.task_form.open && primary(ui, &p, "＋ 新建任务", 116.0).clicked() {
                    self.act(Act::NewTask);
                }
            });
        });
        ui.add_space(8.0);

        // 关键词搜索
        ui.horizontal(|ui| {
            ui.label(RichText::new("搜索").size(12.0).color(p.sub));
            ui.add(
                egui::TextEdit::singleline(&mut self.task_query)
                    .hint_text("按任务名称筛选…")
                    .desired_width(220.0),
            );
        });
        ui.add_space(8.0);

        // 数据快照（含名称/优先级/状态/预计/完成番茄/截止）
        let query = self.task_query.trim().to_lowercase();
        let mut list: Vec<(
            String,
            String,
            String,
            String,
            u32,
            u32,
            Option<i64>,
            TaskStatus,
            TaskPriority,
        )> = {
            let st = self.core.lock();
            st.tasks
                .iter()
                .map(|t| {
                    let done = st
                        .sessions
                        .iter()
                        .filter(|s| s.title.contains(&t.title))
                        .count() as u32;
                    (
                        t.id.clone(),
                        t.title.clone(),
                        t.description.clone(),
                        t.priority.label().to_string(),
                        t.estimated_pomodoros,
                        done,
                        t.due_at,
                        t.status,
                        t.priority,
                    )
                })
                .collect()
        };
        list.retain(|(_, title, desc, _, _, _, _, _, _)| {
            query.is_empty()
                || title.to_lowercase().contains(&query)
                || desc.to_lowercase().contains(&query)
        });
        // 按优先级、状态（未完成在前）、截止时间排序
        list.sort_by(|a, b| {
            let sa = match a.7 {
                TaskStatus::InProgress => 0,
                TaskStatus::Pending => 1,
                TaskStatus::Completed => 2,
                TaskStatus::Archived => 3,
            };
            let sb = match b.7 {
                TaskStatus::InProgress => 0,
                TaskStatus::Pending => 1,
                TaskStatus::Completed => 2,
                TaskStatus::Archived => 3,
            };
            (sa, a.8.rank(), a.6.unwrap_or(i64::MAX)).cmp(&(
                sb,
                b.8.rank(),
                b.6.unwrap_or(i64::MAX),
            ))
        });

        let mut acts: Vec<Act> = Vec::new();
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if list.is_empty() {
                    theme::card_frame(&p).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add_space(34.0);
                        ui.vertical_centered(|ui| {
                            ui.label(
                                RichText::new(if query.is_empty() {
                                    "还没有任务"
                                } else {
                                    "没有匹配的任务"
                                })
                                .size(14.0)
                                .color(p.sub),
                            );
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new("点击右上角「新建任务」开始规划")
                                    .size(12.0)
                                    .color(p.faint),
                            );
                        });
                        ui.add_space(34.0);
                    });
                    return;
                }
                for (id, title, desc, prio_label, estimated, done, due_at, status, priority) in
                    &list
                {
                    theme::card_frame(&p).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            // 优先级色点
                            let dot = match priority {
                                TaskPriority::High => p.accent,
                                TaskPriority::Medium => p.amber,
                                TaskPriority::Low => p.green,
                            };
                            ui.painter().circle_filled(
                                egui::pos2(ui.cursor().min.x + 5.0, ui.cursor().min.y + 10.0),
                                4.0,
                                dot,
                            );
                            ui.add_space(12.0);
                            ui.vertical(|ui| {
                                let name_color = if *status == TaskStatus::Completed {
                                    p.faint
                                } else {
                                    p.text
                                };
                                ui.label(RichText::new(title).size(13.5).color(name_color));
                                if !desc.is_empty() {
                                    ui.label(RichText::new(desc).size(11.5).color(p.sub));
                                }
                                ui.horizontal(|ui| {
                                    chip(ui, &p, prio_label, dot, p.inset);
                                    ui.add_space(4.0);
                                    chip(ui, &p, status.label(), p.sub, p.inset);
                                    ui.add_space(4.0);
                                    ui.label(
                                        RichText::new(format!("番茄 {}/{}", done, estimated))
                                            .size(11.5)
                                            .color(p.sub),
                                    );
                                    if let Some(due) = due_at {
                                        ui.add_space(4.0);
                                        ui.label(
                                            RichText::new(format!(
                                                "截止 {}",
                                                from_ts(*due).format("%m-%d %H:%M")
                                            ))
                                            .size(11.5)
                                            .color(p.sub),
                                        );
                                    }
                                });
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ghost(ui, &p, "删除", 48.0).clicked() {
                                    acts.push(Act::DeleteTask(id.clone()));
                                }
                                // 状态快捷切换：点 chip 在 待办→进行中→已完成→归档 间轮转
                                let next = match status {
                                    TaskStatus::Pending => TaskStatus::InProgress,
                                    TaskStatus::InProgress => TaskStatus::Completed,
                                    TaskStatus::Completed => TaskStatus::Archived,
                                    TaskStatus::Archived => TaskStatus::Pending,
                                };
                                if button(
                                    ui,
                                    &p,
                                    status.label(),
                                    BtnStyle {
                                        fill: p.inset,
                                        text: p.sub,
                                        border: Some(p.line),
                                    },
                                    68.0,
                                )
                                .clicked()
                                {
                                    acts.push(Act::SetTaskStatus(id.clone(), next));
                                }
                            });
                        });
                    });
                    ui.add_space(6.0);
                }
            });
        for a in acts {
            match &a {
                Act::DeleteTask(id) => {
                    let name = self
                        .core
                        .lock()
                        .tasks
                        .iter()
                        .find(|t| &t.id == id)
                        .map(|t| t.title.clone())
                        .unwrap_or_default();
                    self.confirm = Some(Confirm::DeleteTask(id.clone(), name));
                }
                _ => self.act(a),
            }
        }
    }

    fn page_reminders(&mut self, ui: &mut egui::Ui) {
        let p = self.pal;
        // 「删」上膛后 6 秒无人确认就自动撤回，避免一直挂在待删状态
        if let Some((_, t)) = self.del_armed {
            if ui.input(|i| i.time) - t > 6.0 {
                self.del_armed = None;
            }
        }
        ui.horizontal(|ui| {
            h2(ui, &p, "提醒");
            ui.add_space(6.0);
            let n = self.core.lock().reminders.len();
            chip(ui, &p, &format!("{} 条", n), p.sub, p.inset);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if !self.form.open && primary(ui, &p, "＋ 新建提醒", 116.0).clicked() {
                    self.act(Act::NewReminder);
                }
            });
        });
        ui.add_space(10.0);

        let list: Vec<(String, String, String, bool, u32)> = {
            let st = self.core.lock();
            st.reminders
                .iter()
                .map(|r| {
                    (
                        r.title.clone(),
                        r.schedule_text(),
                        r.next_text(),
                        r.enabled,
                        r.snooze_min,
                    )
                })
                .collect()
        };

        let mut acts: Vec<Act> = Vec::new();
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if list.is_empty() {
                    theme::card_frame(&p).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add_space(34.0);
                        ui.vertical_centered(|ui| {
                            ui.label(RichText::new("还没有提醒").size(14.0).color(p.sub));
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(
                                    "支持仅一次 / 每天 / 工作日 / 每周 / 每月 / 每 N 分钟",
                                )
                                .size(12.0)
                                .color(p.faint),
                            );
                        });
                        ui.add_space(34.0);
                    });
                    return;
                }
                theme::card_frame(&p).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let fh = ui.available_height();
                    if fh > 140.0 {
                        ui.set_min_height(fh - 4.0);
                    }
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for (i, (title, sched, next, enabled, snooze)) in list.iter().enumerate() {
                        if i > 0 {
                            ui.add_space(6.0);
                            hr(ui, &p);
                            ui.add_space(6.0);
                        }
                        ui.horizontal(|ui| {
                            let (dot_rect, _) =
                                ui.allocate_exact_size(egui::vec2(10.0, 10.0), Sense::hover());
                            ui.painter().circle_filled(
                                dot_rect.center(),
                                4.0,
                                if *enabled { p.accent } else { p.track },
                            );
                            ui.add_space(2.0);
                            ui.vertical(|ui| {
                                ui.label(
                                    RichText::new(title)
                                        .size(14.0)
                                        .color(if *enabled { p.text } else { p.faint })
                                        .strong(),
                                );
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(sched).size(11.5).color(p.sub));
                                    ui.label(RichText::new("·").size(11.5).color(p.faint));
                                    ui.label(
                                        RichText::new(format!("下次 {}", next))
                                            .size(11.5)
                                            .color(if *enabled { p.green } else { p.faint }),
                                    );
                                    ui.label(
                                        RichText::new(format!("· 稍后 {} 分钟", snooze))
                                            .size(11.5)
                                            .color(p.faint),
                                    );
                                });
                            });
                            let armed = self.del_armed.map(|(ii, _)| ii) == Some(i);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if armed {
                                    if button(
                                        ui,
                                        &p,
                                        "确认删除",
                                        BtnStyle {
                                            fill: p.accent,
                                            text: Color32::WHITE,
                                            border: None,
                                        },
                                        84.0,
                                    )
                                    .clicked()
                                    {
                                        acts.push(Act::DeleteReminder(i));
                                        self.del_armed = None;
                                    }
                                    ui.add_space(6.0);
                                    if ghost(ui, &p, "取消", 52.0).clicked() {
                                        self.del_armed = None;
                                    }
                                } else {
                                    if mini_icon(ui, &p, "删", false) {
                                        self.del_armed = Some((i, ui.input(|x| x.time)));
                                    }
                                    if mini_icon(ui, &p, "改", false) {
                                        acts.push(Act::EditReminder(i));
                                    }
                                    let mut on = *enabled;
                                    if toggle(ui, &p, &mut on) {
                                        acts.push(Act::ToggleReminder(i, on));
                                    }
                                }
                            });
                        });
                    }
                    ui.add_space(4.0);
                });
                ui.add_space(12.0);
            });

        for a in acts {
            self.act(a);
        }
    }

    // ============================ 页面：统计 ============================

    fn page_stats(&mut self, ui: &mut egui::Ui) {
        let p = self.pal;
        let (count, mins, week, total, recent) = {
            let st = self.core.lock();
            let week = st.week_counts();
            let mut recent: Vec<(String, String, i64)> = st
                .sessions
                .iter()
                .rev()
                .take(6)
                .map(|s| {
                    (
                        from_ts(s.ts).format("%m-%d %H:%M").to_string(),
                        s.title.clone(),
                        s.secs,
                    )
                })
                .collect();
            (
                st.today_focus_count(),
                st.today_focus_minutes(),
                week,
                st.sessions.len(),
                { recent.drain(..).collect::<Vec<_>>() },
            )
        };
        ui.horizontal(|ui| {
            h2(ui, &p, "统计");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if button(
                    ui,
                    &p,
                    "清空记录",
                    BtnStyle {
                        fill: p.card,
                        text: p.sub,
                        border: Some(p.line),
                    },
                    92.0,
                )
                .clicked()
                {
                    self.act(Act::ClearSessions);
                }
            });
        });
        ui.add_space(10.0);

        ui.horizontal(|ui| {
            let w = (ui.available_width() - 12.0 * 3.0) / 4.0;
            kpi_card(ui, &p, w, &format!("{}", count), "今日专注轮数", p.accent);
            kpi_card(ui, &p, w, &format!("{}", mins), "今日专注分钟", p.green);
            kpi_card(ui, &p, w, &format!("{}", total), "累计完成轮数", p.amber);
            let avg = if week.iter().map(|x| x.1).sum::<u32>() > 0 {
                week.iter().map(|x| x.1).sum::<u32>() as f32 / 7.0
            } else {
                0.0
            };
            kpi_card(ui, &p, w, &format!("{:.1}", avg), "近 7 天日均轮数", p.text);
        });

        ui.add_space(12.0);

        ui.horizontal_top(|ui| {
            let chart_w = ui.available_width() - 268.0;
            ui.allocate_ui_with_layout(
                egui::vec2(chart_w, ui.available_height()),
                Layout::top_down(Align::Min),
                |ui| {
                    theme::card_frame(&p).show(ui, |ui| {
                        ui.set_width(chart_w - 32.0);
                        let fh = ui.available_height();
                        if fh > 200.0 {
                            ui.set_min_height(fh);
                        }
                        ui.horizontal(|ui| {
                            h2(ui, &p, "近 7 天专注");
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                chip(ui, &p, "轮 / 天", p.sub, p.inset);
                            });
                        });
                        ui.add_space(8.0);
                        let h = (ui.available_height() - 12.0).max(150.0);
                        let (rect, _) = ui.allocate_exact_size(
                            egui::vec2(ui.available_width(), h),
                            Sense::hover(),
                        );
                        let max = week.iter().map(|x| x.1).max().unwrap_or(0).max(4) as f32;
                        let n = week.len().max(1);
                        let gap = 10.0;
                        let bw = (rect.width() - gap * (n as f32 - 1.0) - 8.0) / n as f32;
                        for (i, (label, val, _)) in week.iter().enumerate() {
                            let x = rect.left() + 4.0 + i as f32 * (bw + gap);
                            let bh = (rect.height() - 26.0) * (*val as f32 / max);
                            let base = rect.bottom() - 20.0;
                            let bar = Rect::from_min_size(
                                egui::pos2(x, base - bh.max(3.0)),
                                egui::vec2(bw, bh.max(3.0)),
                            );
                            let is_today = i + 1 == week.len();
                            ui.painter().rect_filled(
                                Rect::from_min_size(
                                    egui::pos2(x, rect.top() + 4.0),
                                    egui::vec2(bw, rect.height() - 26.0),
                                ),
                                Rounding::same(7.0f32),
                                p.inset,
                            );
                            ui.painter().rect_filled(
                                bar,
                                Rounding::same(7.0f32),
                                if is_today {
                                    p.accent
                                } else {
                                    p.accent.gamma_multiply(0.42)
                                },
                            );
                            if *val > 0 {
                                ui.painter().text(
                                    egui::pos2(x + bw * 0.5, bar.top() - 9.0),
                                    Align2::CENTER_CENTER,
                                    format!("{}", val),
                                    FontId::proportional(11.0),
                                    p.sub,
                                );
                            }
                            ui.painter().text(
                                egui::pos2(x + bw * 0.5, rect.bottom() - 8.0),
                                Align2::CENTER_CENTER,
                                label,
                                FontId::proportional(10.5),
                                if is_today { p.text } else { p.faint },
                            );
                        }
                    });
                },
            );
            ui.add_space(12.0);
            ui.allocate_ui_with_layout(
                egui::vec2(256.0, ui.available_height()),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.set_width(256.0);
                    theme::card_frame(&p).show(ui, |ui| {
                        ui.set_width(224.0);
                        let fh = ui.available_height();
                        if fh > 120.0 {
                            ui.set_min_height(fh);
                        }
                        h2(ui, &p, "最近记录");
                        ui.add_space(8.0);
                        if recent.is_empty() {
                            ui.label(
                                RichText::new("完成一次专注后会出现在这里")
                                    .size(12.0)
                                    .color(p.faint),
                            );
                        }
                        let list_h = (ui.available_height() - 6.0).max(60.0);
                        egui::ScrollArea::vertical()
                            .max_height(list_h)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                for (t, title, secs) in &recent {
                                    ui.horizontal(|ui| {
                                        ui.vertical(|ui| {
                                            ui.label(RichText::new(title).size(12.5).color(p.text));
                                            ui.label(RichText::new(t).size(10.5).color(p.faint));
                                        });
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                ui.label(
                                                    RichText::new(format!("{} 分", secs / 60))
                                                        .size(11.5)
                                                        .color(p.sub),
                                                );
                                            },
                                        );
                                    });
                                    ui.add_space(6.0);
                                    hr(ui, &p);
                                    ui.add_space(6.0);
                                }
                            });
                    });
                },
            );
        });
    }

    // ============================ 页面：设置 ============================

    fn page_settings(&mut self, ui: &mut egui::Ui) {
        let p = self.pal;
        let before = self.core.lock().settings.clone();
        let mut s = before.clone();

        ui.horizontal(|ui| {
            h2(ui, &p, "设置");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if button(
                    ui,
                    &p,
                    "打开数据目录",
                    BtnStyle {
                        fill: p.card,
                        text: p.sub,
                        border: Some(p.line),
                    },
                    108.0,
                )
                .clicked()
                {
                    self.act(Act::OpenDataDir);
                }
            });
        });
        ui.add_space(10.0);

        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let col_w = (ui.available_width() - 12.0) / 2.0;
                ui.horizontal_top(|ui| {
                    ui.allocate_ui_with_layout(
                        egui::vec2(col_w, ui.available_height()),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_width(col_w);
                            theme::card_frame(&p).show(ui, |ui| {
                                ui.set_width(col_w - 32.0);
                                h2(ui, &p, "番茄参数");
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new("修改后从下一段计时开始生效")
                                        .size(11.5)
                                        .color(p.faint),
                                );
                                ui.add_space(10.0);
                                num_row(ui, &p, "专注时长", &mut s.focus_min, 1, 120, "分钟");
                                num_row(ui, &p, "短休息", &mut s.short_break_min, 1, 60, "分钟");
                                num_row(ui, &p, "长休息", &mut s.long_break_min, 1, 120, "分钟");
                                num_row(ui, &p, "长休息间隔", &mut s.long_break_every, 1, 12, "轮");
                                ui.add_space(2.0);
                                bool_row(ui, &p, "自动开始下一段", &mut s.auto_start_next);
                            });
                            ui.add_space(12.0);
                            theme::card_frame(&p).show(ui, |ui| {
                                ui.set_width(col_w - 32.0);
                                h2(ui, &p, "通知与防遗漏");
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new("弹窗必须手动关闭，避免漏看")
                                        .size(11.5)
                                        .color(p.faint),
                                );
                                ui.add_space(10.0);
                                bool_row(ui, &p, "开启提示音", &mut s.sound_enabled);
                                num_row(ui, &p, "提示音重复", &mut s.repeat_times, 1, 5, "遍");
                                num_row(ui, &p, "错过补弹时限", &mut s.grace_min, 0, 240, "分钟");
                                num_row(
                                    ui,
                                    &p,
                                    "默认稍后提醒",
                                    &mut s.default_snooze,
                                    1,
                                    60,
                                    "分钟",
                                );
                                ui.add_space(6.0);
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("提示音文件").size(12.5).color(p.sub));
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if button(
                                            ui,
                                            &p,
                                            "试听",
                                            BtnStyle {
                                                fill: p.inset,
                                                text: p.sub,
                                                border: None,
                                            },
                                            56.0,
                                        )
                                        .clicked()
                                        {
                                            let path = if s.sound_path.trim().is_empty() {
                                                store::builtin_chime()
                                            } else {
                                                std::path::PathBuf::from(s.sound_path.trim())
                                            };
                                            core::play_sound(path.to_string_lossy().to_string(), 1);
                                        }
                                    });
                                });
                                ui.add(
                                    egui::TextEdit::singleline(&mut s.sound_path)
                                        .hint_text("留空使用内置铃声，或填入 .wav 路径")
                                        .desired_width(ui.available_width()),
                                );
                            });
                        },
                    );
                    ui.add_space(12.0);
                    ui.allocate_ui_with_layout(
                        egui::vec2(col_w, ui.available_height()),
                        Layout::top_down(Align::Min),
                        |ui| {
                            ui.set_width(col_w);
                            theme::card_frame(&p).show(ui, |ui| {
                                ui.set_width(col_w - 32.0);
                                h2(ui, &p, "窗口与外观");
                                ui.add_space(10.0);
                                bool_row(ui, &p, "关闭窗口时收起到托盘", &mut s.close_to_tray);
                                bool_row(ui, &p, "深色主题", &mut s.dark);
                                // 开机自启：真相源是注册表，不进 data.json。开关变化立即写入，失败回滚并提示。
                                let mut auto = self.autostart;
                                if bool_row(ui, &p, "开机自动启动", &mut auto) {
                                    match core::set_autostart(auto) {
                                        Ok(()) => {
                                            self.autostart = auto;
                                            self.core.lock().toast(if auto {
                                                "已开启开机自启（登录时静默进托盘）"
                                            } else {
                                                "已关闭开机自启"
                                            });
                                        }
                                        Err(e) => {
                                            self.core
                                                .lock()
                                                .toast(format!("设置开机自启失败：{e}"));
                                        }
                                    }
                                }
                                ui.label(
                                    RichText::new(if self.autostart {
                                        "开机后自动运行并收进托盘，提醒照常弹出"
                                    } else {
                                        "开机自启只写入当前用户的启动项，无需管理员权限"
                                    })
                                    .size(11.5)
                                    .color(p.faint),
                                );
                                ui.add_space(6.0);
                                ui.label(
                                    RichText::new(
                                        "收起后提醒照常弹出；从托盘菜单「显示主窗口」可恢复",
                                    )
                                    .size(11.5)
                                    .color(p.faint),
                                );
                            });
                            theme::card_frame(&p).show(ui, |ui| {
                                ui.set_width(col_w - 32.0);
                                h2(ui, &p, "定时关机 / 重启");
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new("到点自动关机或重启，执行前留 30 秒可取消")
                                        .size(11.5)
                                        .color(p.faint),
                                );
                                ui.add_space(10.0);

                                let (task, now_ts) = {
                                    let st = self.core.lock();
                                    (st.power, to_ts(now()))
                                };

                                if let Some(t) = task {
                                    let left = (t.at - now_ts).max(0);
                                    let hh = left / 3600;
                                    let mm = (left % 3600) / 60;
                                    let ss = left % 60;
                                    ui.label(
                                        RichText::new(format!(
                                            "{} · {}",
                                            t.kind.name(),
                                            from_ts(t.at).format("%m-%d %H:%M")
                                        ))
                                        .size(13.0)
                                        .color(p.text),
                                    );
                                    ui.add_space(2.0);
                                    let left_text = if hh > 0 {
                                        format!("还剩 {} 小时 {} 分", hh, mm)
                                    } else if mm > 0 {
                                        format!("还剩 {} 分 {} 秒", mm, ss)
                                    } else {
                                        format!("还剩 {} 秒", ss)
                                    };
                                    ui.label(RichText::new(left_text).size(11.5).color(p.amber));
                                    ui.add_space(10.0);
                                    if button(
                                        ui,
                                        &p,
                                        "取消安排",
                                        BtnStyle {
                                            fill: p.inset,
                                            text: p.text,
                                            border: Some(p.line),
                                        },
                                        96.0,
                                    )
                                    .clicked()
                                    {
                                        self.core.lock().power = None;
                                        self.core.lock().dirty = true;
                                        // 若系统那边已经进入倒计时，一并中止
                                        core::abort_power();
                                        self.core.lock().toast("已取消定时电源任务");
                                    }
                                } else {
                                    ui.horizontal(|ui| {
                                        for (kind, label) in [
                                            (PowerKind::Shutdown, "关机"),
                                            (PowerKind::Restart, "重启"),
                                        ] {
                                            let on = self.power_kind == kind;
                                            let st = if on {
                                                BtnStyle {
                                                    fill: p.accent,
                                                    text: Color32::WHITE,
                                                    border: None,
                                                }
                                            } else {
                                                BtnStyle {
                                                    fill: p.inset,
                                                    text: p.sub,
                                                    border: Some(p.line),
                                                }
                                            };
                                            if button(ui, &p, label, st, 68.0).clicked() {
                                                self.power_kind = kind;
                                            }
                                            ui.add_space(6.0);
                                        }
                                    });
                                    ui.add_space(8.0);
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new("时间").size(12.5).color(p.sub));
                                        ui.add_space(6.0);
                                        ui.add(
                                            egui::TextEdit::singleline(&mut self.power_time)
                                                .hint_text("HH:MM")
                                                .desired_width(78.0),
                                        );
                                        ui.add_space(8.0);
                                        if button(
                                            ui,
                                            &p,
                                            "安排",
                                            BtnStyle {
                                                fill: p.inset,
                                                text: p.text,
                                                border: Some(p.line),
                                            },
                                            64.0,
                                        )
                                        .clicked()
                                        {
                                            match next_at(&self.power_time) {
                                                Some(at) => {
                                                    // 关机/重启不可撤销，先弹二次确认
                                                    self.pending_power = Some(PowerTask {
                                                        kind: self.power_kind,
                                                        at,
                                                    });
                                                    self.confirm = Some(Confirm::Power);
                                                }
                                                None => {
                                                    self.core.lock().toast("时间格式应为 HH:MM");
                                                }
                                            }
                                        }
                                    });
                                    ui.add_space(6.0);
                                    ui.label(
                                        RichText::new("若该时刻今天已过，会自动安排到明天")
                                            .size(10.5)
                                            .color(p.faint),
                                    );
                                }
                            });
                            ui.add_space(12.0);
                            theme::card_frame(&p).show(ui, |ui| {
                                ui.set_width(col_w - 32.0);
                                h2(ui, &p, "天气");
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new("标题栏显示当日天气，城市名会自动解析为坐标")
                                        .size(11.5)
                                        .color(p.faint),
                                );
                                ui.add_space(10.0);
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("城市").size(12.5).color(p.sub));
                                    let w = ui.available_width();
                                    ui.allocate_ui_with_layout(
                                        egui::vec2(w, 24.0),
                                        Layout::right_to_left(Align::Center),
                                        |ui| {
                                            if button(
                                                ui,
                                                &p,
                                                "刷新天气",
                                                BtnStyle {
                                                    fill: p.inset,
                                                    text: p.sub,
                                                    border: None,
                                                },
                                                80.0,
                                            )
                                            .clicked()
                                            {
                                                crate::weather::request_refresh(&self.core);
                                                self.core.repaint();
                                                self.core.lock().toast("正在刷新天气…");
                                            }
                                        },
                                    );
                                });
                                let city_resp = ui.add(
                                    egui::TextEdit::singleline(&mut s.weather_city)
                                        .hint_text("北京 / 上海 / 深圳 …")
                                        .desired_width(ui.available_width()),
                                );
                                // 输入完成（失焦或回车）且城市确实变了，才去重新解析，避免逐字请求
                                if city_resp.lost_focus() && s.weather_city != before.weather_city {
                                    crate::weather::request_refresh(&self.core);
                                    self.core.lock().toast("城市已更新，正在重新获取天气…");
                                }
                                ui.add_space(6.0);
                                let (cur, werr, wload) = {
                                    let sl =
                                        self.core.weather.lock().unwrap_or_else(|e| e.into_inner());
                                    (
                                        sl.data.as_ref().map(|w| w.coord.full.clone()),
                                        sl.error.clone(),
                                        sl.loading,
                                    )
                                };
                                match cur {
                                    Some(full) => {
                                        ui.label(
                                            RichText::new(format!("当前位置：{full}"))
                                                .size(11.5)
                                                .color(p.sub),
                                        );
                                    }
                                    None => {
                                        ui.label(
                                            RichText::new(if wload {
                                                "正在解析位置…"
                                            } else {
                                                "尚未取到位置"
                                            })
                                            .size(11.5)
                                            .color(p.faint),
                                        );
                                    }
                                }
                                if let Some(e) = werr {
                                    ui.label(RichText::new(e).size(10.5).color(p.accent));
                                }
                            });
                            ui.add_space(12.0);
                            ui.add_space(12.0);
                            theme::card_frame(&p).show(ui, |ui| {
                                ui.set_width(col_w - 32.0);
                                h2(ui, &p, "数据");
                                ui.add_space(10.0);
                                let (rc, sc) = {
                                    let st = self.core.lock();
                                    (st.reminders.len(), st.sessions.len())
                                };
                                ui.label(
                                    RichText::new(format!("提醒 {} 条 · 专注记录 {} 条", rc, sc))
                                        .size(12.0)
                                        .color(p.sub),
                                );
                                ui.label(
                                    RichText::new("数据以 JSON 保存在 %APPDATA%\\PomodoroDesktop")
                                        .size(11.5)
                                        .color(p.faint),
                                );
                            });
                        },
                    );
                });
            });

        if s != before {
            let mut st = self.core.lock();
            st.settings = s.clone();
            // 当前阶段剩余时间随参数同步（仅在未运行时）
            if !st.pomo.running {
                let total = st.pomo.phase.minutes(&st.settings) as i64 * 60;
                if st.pomo.paused_remaining > total {
                    st.pomo.paused_remaining = total;
                }
            }
            st.dirty = true;
        }
    }

    // ============================ 天气卡片 ============================

    /// 点击标题栏天气块展开的卡片：常驻显示，点「刷新」才更新，点空白处或 Esc 关闭。
    /// 与 tooltip 不同，它不随鼠标移出而消失，可以放心点按钮。
    fn weather_popup(&mut self, ctx: &egui::Context) {
        let anchor = match (self.weather_pop, self.weather_anchor) {
            (true, Some(r)) => r,
            // 首帧标题栏还没绘制出 anchor，先等一帧，不要清掉展开状态
            (true, None) => return,
            _ => {
                self.weather_pop_rect = None;
                return;
            }
        };
        let p = self.pal;
        let v = weather_view(&self.core);

        const CARD_W: f32 = 256.0;
        let screen = ctx.screen_rect();
        // 卡片右上角对齐天气块右边缘，紧贴标题栏下方
        let off_x = anchor.right() - screen.right();
        let off_y = anchor.bottom() + 10.0;

        let mut do_refresh = false;
        let mut do_close = false;

        let area = egui::Area::new(egui::Id::new("weather-card"))
            .order(egui::Order::Foreground)
            .anchor(Align2::RIGHT_TOP, [off_x, off_y])
            .movable(false)
            .show(ctx, |ui| {
                let frame = Frame::none()
                    .fill(p.card)
                    .rounding(Rounding::same(14.0f32))
                    .stroke(Stroke::new(1.0f32, p.line))
                    .shadow(egui::epaint::Shadow {
                        offset: egui::vec2(0.0, 10.0),
                        blur: 28.0,
                        spread: 0.0,
                        color: p.shadow,
                    })
                    .inner_margin(16.0);
                frame.show(ui, |ui| {
                    ui.set_width(CARD_W - 32.0);
                    ui.spacing_mut().item_spacing.y = 5.0;

                    // 抬头：完整地名 + 关闭
                    ui.horizontal(|ui| {
                        let title = if v.full.is_empty() {
                            "当日天气".to_string()
                        } else {
                            v.full.clone()
                        };
                        ui.label(RichText::new(title).size(11.5).color(p.faint));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let (rect, resp) =
                                ui.allocate_exact_size(egui::vec2(20.0, 18.0), Sense::click());
                            if resp.hovered() {
                                ui.painter()
                                    .rect_filled(rect, Rounding::same(6.0f32), p.inset);
                            }
                            let c = rect.center();
                            let col = if resp.hovered() { p.accent } else { p.faint };
                            for (a, b) in [
                                (
                                    egui::pos2(c.x - 3.5, c.y - 3.5),
                                    egui::pos2(c.x + 3.5, c.y + 3.5),
                                ),
                                (
                                    egui::pos2(c.x + 3.5, c.y - 3.5),
                                    egui::pos2(c.x - 3.5, c.y + 3.5),
                                ),
                            ] {
                                ui.painter().line_segment([a, b], Stroke::new(1.2f32, col));
                            }
                            if resp.clicked() {
                                do_close = true;
                            }
                        });
                    });

                    ui.add_space(10.0);

                    // 主体：图标 + 温度 + 描述
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(egui::vec2(32.0, 32.0), Sense::hover());
                        draw_weather_icon(ui.painter(), r.shrink(5.0), v.kind, &p, v.ok);
                        if !v.temp.is_empty() {
                            ui.label(RichText::new(&v.temp).size(26.0).color(p.text).strong());
                        }
                        if !v.desc.is_empty() {
                            ui.label(RichText::new(&v.desc).size(13.0).color(p.sub));
                        }
                    });

                    ui.add_space(10.0);
                    hr(ui, &p);
                    ui.add_space(8.0);

                    if v.ok {
                        if let (Some(h), Some(l)) = (v.high, v.low) {
                            wkv(
                                ui,
                                &p,
                                "最高 / 最低",
                                format!("{}° / {}°", h.round() as i32, l.round() as i32),
                            );
                        }
                        if let Some(w) = v.wind {
                            let tail = if v.night { "（夜间）" } else { "" };
                            wkv(ui, &p, "风速", format!("{:.0} km/h{}", w, tail));
                        }
                        if !v.obs.is_empty() {
                            wkv(ui, &p, "观测时间", v.obs.clone());
                        }
                        if let Some(t) = &v.updated {
                            wkv(ui, &p, "本地刷新", t.clone());
                        }
                    } else if let Some(e) = &v.err {
                        ui.label(RichText::new(e).size(11.0).color(p.accent));
                        ui.add_space(4.0);
                    }

                    if v.loading {
                        ui.label(RichText::new("正在刷新…").size(11.0).color(p.faint));
                        ui.add_space(4.0);
                    } else if v.ok {
                        if let Some(e) = &v.err {
                            ui.label(
                                RichText::new(format!("上次刷新失败：{e}"))
                                    .size(10.5)
                                    .color(p.accent),
                            );
                            ui.add_space(4.0);
                        }
                    }

                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if button(
                            ui,
                            &p,
                            if v.loading {
                                "刷新中…"
                            } else {
                                "立即刷新"
                            },
                            BtnStyle {
                                fill: p.inset,
                                text: p.sub,
                                border: None,
                            },
                            92.0,
                        )
                        .clicked()
                        {
                            do_refresh = true;
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(RichText::new("数据源 Open-Meteo").size(10.0).color(p.faint));
                        });
                    });
                });
            });

        let rect = area.response.rect;
        self.weather_pop_rect = Some(rect);

        if do_close {
            self.weather_pop = false;
        }
        if do_refresh {
            crate::weather::request_refresh(&self.core);
            self.core.repaint();
        }

        // 点击卡片与触发块以外的位置、或按 Esc 关闭
        let pressed_outside = ctx.input(|i| i.pointer.any_pressed())
            && ctx
                .input(|i| i.pointer.interact_pos())
                .map_or(false, |q| !rect.contains(q) && !anchor.contains(q));
        let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        if pressed_outside || esc {
            self.weather_pop = false;
        }
    }

    // ============================ 抽屉：新建任务 ============================

    fn task_form_sheet(&mut self, ctx: &egui::Context) {
        let p = self.pal;
        let mut close = false;
        let mut do_save = false;

        egui::Area::new("task-sheet-area".into())
            .anchor(Align2::RIGHT_TOP, [-14.0, 56.0])
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                let frame = Frame::none()
                    .fill(p.card)
                    .rounding(Rounding::same(14.0f32))
                    .stroke(Stroke::new(1.0f32, p.line))
                    .shadow(egui::epaint::Shadow {
                        offset: egui::vec2(0.0, 10.0),
                        blur: 28.0,
                        spread: 0.0,
                        color: p.shadow,
                    })
                    .inner_margin(18.0);
                frame.show(ui, |ui| {
                    ui.set_width(396.0);
                    ui.horizontal(|ui| {
                        h2(ui, &p, "新建任务");
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let (rect, resp) =
                                ui.allocate_exact_size(egui::vec2(28.0, 26.0), Sense::click());
                            let c = rect.center();
                            let col = if resp.hovered() { p.accent } else { p.sub };
                            for (a, b) in [
                                (
                                    egui::pos2(c.x - 4.0, c.y - 4.0),
                                    egui::pos2(c.x + 4.0, c.y + 4.0),
                                ),
                                (
                                    egui::pos2(c.x + 4.0, c.y - 4.0),
                                    egui::pos2(c.x - 4.0, c.y + 4.0),
                                ),
                            ] {
                                ui.painter().line_segment([a, b], Stroke::new(1.3f32, col));
                            }
                            if resp.clicked() {
                                close = true;
                            }
                        });
                    });
                    ui.add_space(8.0);
                    hr(ui, &p);
                    ui.add_space(10.0);

                    let scroll_h = (ctx.screen_rect().height() - 200.0).max(260.0);
                    egui::ScrollArea::vertical()
                        .max_height(scroll_h)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            field_label(ui, &p, "任务名称（必填）");
                            ui.add(
                                egui::TextEdit::singleline(&mut self.task_form.title)
                                    .hint_text("例如：完成项目方案初稿")
                                    .desired_width(ui.available_width()),
                            );
                            ui.add_space(10.0);

                            field_label(ui, &p, "任务描述");
                            ui.add(
                                egui::TextEdit::multiline(&mut self.task_form.description)
                                    .hint_text("补充说明（可选）")
                                    .desired_rows(3)
                                    .desired_width(ui.available_width()),
                            );
                            ui.add_space(10.0);

                            field_label(ui, &p, "优先级");
                            ui.horizontal(|ui| {
                                for prio in
                                    [TaskPriority::Low, TaskPriority::Medium, TaskPriority::High]
                                {
                                    let selected = self.task_form.priority == prio;
                                    let dot = match prio {
                                        TaskPriority::High => p.accent,
                                        TaskPriority::Medium => p.amber,
                                        TaskPriority::Low => p.green,
                                    };
                                    if button(
                                        ui,
                                        &p,
                                        prio.label(),
                                        BtnStyle {
                                            fill: if selected { dot } else { p.inset },
                                            text: if selected { p.card } else { p.sub },
                                            border: None,
                                        },
                                        52.0,
                                    )
                                    .clicked()
                                    {
                                        self.task_form.priority = prio;
                                    }
                                }
                            });
                            ui.add_space(10.0);

                            field_label(ui, &p, "预计番茄数");
                            ui.horizontal(|ui| {
                                ui.add(
                                    egui::DragValue::new(&mut self.task_form.estimated)
                                        .range(1..=100),
                                );
                                ui.label(RichText::new("个").size(12.5).color(p.sub));
                            });
                            ui.add_space(10.0);

                            field_label(ui, &p, "截止日期（可选）");
                            if bool_row(ui, &p, "设置截止时间", &mut self.task_form.has_due) {
                                // 勾选项被切换时无需额外动作
                            }
                            if self.task_form.has_due {
                                date_select(
                                    ui,
                                    &p,
                                    &mut self.task_form.y,
                                    &mut self.task_form.m,
                                    &mut self.task_form.d,
                                );
                                ui.add_space(4.0);
                                time_select(ui, &p, &mut self.task_form.hh, &mut self.task_form.mm);
                            }
                            ui.add_space(10.0);

                            if !self.task_form.err.is_empty() {
                                ui.label(
                                    RichText::new(&self.task_form.err)
                                        .size(12.0)
                                        .color(p.accent),
                                );
                            }
                        });

                    ui.add_space(12.0);
                    hr(ui, &p);
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if ghost(ui, &p, "取消", 84.0).clicked() {
                            close = true;
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if primary(ui, &p, "创建任务", 104.0).clicked() {
                                do_save = true;
                            }
                        });
                    });
                });
            });

        // 点击遮罩或 Esc 取消
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            close = true;
        }
        if close {
            self.task_form.open = false;
        }
        if do_save {
            self.act(Act::SaveTask);
        }
    }

    // ============================ 抽屉：新建/编辑 ============================

    fn sheet(&mut self, ctx: &egui::Context) {
        if !self.form.open {
            return;
        }
        let p = self.pal;
        let mut close = false;
        let mut do_save = false;

        egui::Area::new("sheet-area".into())
            .anchor(Align2::RIGHT_TOP, [-14.0, 56.0])
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                let frame = Frame::none()
                    .fill(p.card)
                    .rounding(Rounding::same(14.0f32))
                    .stroke(Stroke::new(1.0f32, p.line))
                    .shadow(egui::epaint::Shadow {
                        offset: egui::vec2(0.0, 10.0),
                        blur: 28.0,
                        spread: 0.0,
                        color: p.shadow,
                    })
                    .inner_margin(18.0);
                frame.show(ui, |ui| {
                    ui.set_width(396.0);
                    ui.horizontal(|ui| {
                        h2(
                            ui,
                            &p,
                            if self.form.edit.is_some() {
                                "编辑提醒"
                            } else {
                                "新建提醒"
                            },
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let (rect, resp) =
                                ui.allocate_exact_size(egui::vec2(28.0, 26.0), Sense::click());
                            if resp.hovered() {
                                ui.painter()
                                    .rect_filled(rect, Rounding::same(8.0f32), p.inset);
                            }
                            let c = rect.center();
                            let col = if resp.hovered() { p.accent } else { p.sub };
                            for (a, b) in [
                                (
                                    egui::pos2(c.x - 4.0, c.y - 4.0),
                                    egui::pos2(c.x + 4.0, c.y + 4.0),
                                ),
                                (
                                    egui::pos2(c.x + 4.0, c.y - 4.0),
                                    egui::pos2(c.x - 4.0, c.y + 4.0),
                                ),
                            ] {
                                ui.painter().line_segment([a, b], Stroke::new(1.3f32, col));
                            }
                            if resp.clicked() {
                                close = true;
                            }
                        });
                    });
                    ui.add_space(8.0);
                    hr(ui, &p);
                    ui.add_space(10.0);

                    let scroll_h = (ctx.screen_rect().height() - 200.0).max(260.0);
                    egui::ScrollArea::vertical()
                        .max_height(scroll_h)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 5.0;
                            field_label(ui, &p, "提醒内容");
                            ui.add(
                                egui::TextEdit::singleline(&mut self.form.title)
                                    .hint_text("例如：喝水 / 站会 / 提交日报")
                                    .desired_width(f32::INFINITY),
                            );
                            ui.add_space(6.0);
                            field_label(ui, &p, "备注（可选）");
                            ui.add(
                                egui::TextEdit::singleline(&mut self.form.note)
                                    .hint_text("弹窗里显示的补充说明")
                                    .desired_width(f32::INFINITY),
                            );
                            ui.add_space(8.0);
                            field_label(ui, &p, "提醒频率");
                            ui.horizontal_wrapped(|ui| {
                                let names =
                                    ["仅一次", "每天", "工作日", "每周", "每月", "自定义间隔"];
                                for (i, n) in names.iter().enumerate() {
                                    let sel = self.form.kind == i;
                                    let (r, resp) = {
                                        let galley = ui.painter().layout_no_wrap(
                                            n.to_string(),
                                            FontId::proportional(12.0),
                                            if sel { Color32::WHITE } else { p.sub },
                                        );
                                        let size = galley.size() + egui::vec2(20.0, 12.0);
                                        let (rect, resp) =
                                            ui.allocate_exact_size(size, Sense::click());
                                        ui.painter().rect_filled(
                                            rect,
                                            Rounding::same(8.0f32),
                                            if sel {
                                                p.accent
                                            } else if resp.hovered() {
                                                p.line
                                            } else {
                                                p.inset
                                            },
                                        );
                                        ui.painter().galley(
                                            rect.center() - galley.size() * 0.5,
                                            galley,
                                            if sel { Color32::WHITE } else { p.sub },
                                        );
                                        (rect, resp)
                                    };
                                    let _ = r;
                                    if resp.clicked() {
                                        self.form.kind = i;
                                    }
                                }
                            });

                            if self.form.kind == 3 {
                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    for i in 0..7 {
                                        let sel = self.form.week[i];
                                        let label = weekday_short(i as u32);
                                        let (_, resp) = {
                                            let galley = ui.painter().layout_no_wrap(
                                                label.to_string(),
                                                FontId::proportional(12.0),
                                                if sel { Color32::WHITE } else { p.sub },
                                            );
                                            let (rect, resp) = ui.allocate_exact_size(
                                                egui::vec2(38.0, 30.0),
                                                Sense::click(),
                                            );
                                            ui.painter().rect_filled(
                                                rect,
                                                Rounding::same(8.0f32),
                                                if sel {
                                                    p.accent
                                                } else if resp.hovered() {
                                                    p.line
                                                } else {
                                                    p.inset
                                                },
                                            );
                                            ui.painter().galley(
                                                rect.center() - galley.size() * 0.5,
                                                galley,
                                                if sel { Color32::WHITE } else { p.sub },
                                            );
                                            (rect, resp)
                                        };
                                        if resp.clicked() {
                                            self.form.week[i] = !self.form.week[i];
                                        }
                                    }
                                });
                            }
                            if self.form.kind == 4 {
                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("每月").size(12.5).color(p.sub));
                                    ui.add(
                                        egui::DragValue::new(&mut self.form.month_day)
                                            .range(1..=31),
                                    );
                                    ui.label(RichText::new("号").size(12.5).color(p.sub));
                                });
                            }
                            if self.form.kind == 5 {
                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("每").size(12.5).color(p.sub));
                                    ui.add(
                                        egui::DragValue::new(&mut self.form.interval)
                                            .range(1..=1440)
                                            .speed(1.0),
                                    );
                                    ui.label(
                                        RichText::new("分钟一次，从下面的时间开始")
                                            .size(12.5)
                                            .color(p.sub),
                                    );
                                });
                            }

                            ui.add_space(8.0);
                            field_label(
                                ui,
                                &p,
                                if self.form.kind == 0 {
                                    "日期"
                                } else {
                                    "起始日期"
                                },
                            );
                            date_select(
                                ui,
                                &p,
                                &mut self.form.y,
                                &mut self.form.m,
                                &mut self.form.d,
                            );
                            ui.add_space(6.0);
                            field_label(ui, &p, "时间");
                            time_select(ui, &p, &mut self.form.hh, &mut self.form.mm);
                            if self.form.kind == 5 {
                                ui.add_space(2.0);
                                ui.label(
                                    RichText::new("自定义间隔从此时间开始计算")
                                        .size(11.0)
                                        .color(p.faint),
                                );
                            }

                            ui.add_space(10.0);
                            let half = (ui.available_width() - 12.0) * 0.5;
                            ui.horizontal(|ui| {
                                ui.allocate_ui_with_layout(
                                    egui::vec2(half, 36.0),
                                    Layout::left_to_right(Align::Center),
                                    |ui| {
                                        ui.label(
                                            RichText::new("启用这条提醒").size(12.0).color(p.sub),
                                        );
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                toggle(ui, &p, &mut self.form.enabled);
                                            },
                                        );
                                    },
                                );
                                ui.add_space(12.0);
                                ui.allocate_ui_with_layout(
                                    egui::vec2(half, 36.0),
                                    Layout::left_to_right(Align::Center),
                                    |ui| {
                                        ui.label(
                                            RichText::new("播放提示音").size(12.0).color(p.sub),
                                        );
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                toggle(ui, &p, &mut self.form.sound);
                                            },
                                        );
                                    },
                                );
                            });
                            ui.horizontal(|ui| {
                                ui.allocate_ui_with_layout(
                                    egui::vec2(half, 36.0),
                                    Layout::left_to_right(Align::Center),
                                    |ui| {
                                        ui.label(RichText::new("重复").size(12.0).color(p.sub));
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                ui.label(
                                                    RichText::new("遍").size(11.0).color(p.faint),
                                                );
                                                ui.add(
                                                    egui::DragValue::new(&mut self.form.repeat)
                                                        .range(1..=5),
                                                );
                                            },
                                        );
                                    },
                                );
                                ui.add_space(12.0);
                                ui.allocate_ui_with_layout(
                                    egui::vec2(half, 36.0),
                                    Layout::left_to_right(Align::Center),
                                    |ui| {
                                        ui.label(RichText::new("稍后").size(12.0).color(p.sub));
                                        ui.with_layout(
                                            Layout::right_to_left(Align::Center),
                                            |ui| {
                                                ui.label(
                                                    RichText::new("分").size(11.0).color(p.faint),
                                                );
                                                ui.add(
                                                    egui::DragValue::new(&mut self.form.snooze)
                                                        .range(1..=60),
                                                );
                                            },
                                        );
                                    },
                                );
                            });

                            ui.add_space(4.0);
                            hr(ui, &p);
                            ui.add_space(6.0);
                            // 自动关闭：开关 + 秒数。关闭时=弹窗一直留着等手动确认；
                            // 开启时=弹窗出现 N 秒后自动消失，适合不想被打断的提醒。
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("弹窗自动关闭").size(12.0).color(p.sub));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    toggle(ui, &p, &mut self.form.auto_close);
                                });
                            });
                            if self.form.auto_close {
                                ui.add_space(3.0);
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new("显示").size(11.5).color(p.faint));
                                    ui.add(
                                        egui::DragValue::new(&mut self.form.auto_close_sec)
                                            .range(3..=3600)
                                            .speed(1.0),
                                    );
                                    ui.label(
                                        RichText::new("秒后自动关闭").size(11.5).color(p.faint),
                                    );
                                });
                            } else {
                                ui.label(
                                    RichText::new("关闭：弹窗一直显示，需手动确认")
                                        .size(11.0)
                                        .color(p.faint),
                                );
                            }

                            if !self.form.err.is_empty() {
                                ui.add_space(6.0);
                                ui.label(RichText::new(&self.form.err).size(12.0).color(p.accent));
                            }
                        });

                    ui.add_space(12.0);
                    hr(ui, &p);
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if ghost(ui, &p, "取消", 92.0).clicked() {
                            close = true;
                        }
                        if primary(ui, &p, "保存", 120.0).clicked() {
                            do_save = true;
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(RichText::new("保存后立即生效").size(11.0).color(p.faint));
                        });
                    });
                });
            });

        if close {
            self.form.open = false;
        }
        if do_save {
            self.act(Act::SaveForm);
        }
    }

    /// 破坏性操作的二次确认：遮罩吞掉背景点击，点空白或 Esc 等于取消。
    fn confirm_layer(&mut self, ctx: &egui::Context) {
        let Some(kind) = self.confirm.clone() else {
            return;
        };
        let p = self.pal;
        let sr = ctx.screen_rect();
        let veil = if p.dark {
            Color32::from_rgba_unmultiplied(0, 0, 0, 130)
        } else {
            Color32::from_rgba_unmultiplied(28, 34, 31, 46)
        };
        let mut act: Option<bool> = None;

        egui::Area::new(egui::Id::new("confirm-veil"))
            .order(egui::Order::Foreground)
            .anchor(Align2::LEFT_TOP, [0.0, 0.0])
            .show(ctx, |ui| {
                let (r, resp) = ui.allocate_exact_size(sr.size(), Sense::click());
                ui.painter().rect_filled(r, Rounding::ZERO, veil);
                if resp.clicked() {
                    act = Some(false);
                }
            });

        let (title, lines, cta): (String, Vec<String>, String) = match kind {
            Confirm::ClearStats => (
                "清空统计记录？".into(),
                vec![
                    "所有专注记录都会被删除，图表与累计数字归零。".into(),
                    "此操作无法撤销。".into(),
                ],
                "确认清空".into(),
            ),
            Confirm::Quit => {
                let (running, pending) = {
                    let st = self.core.lock();
                    (
                        st.pomo.running,
                        st.queue.len() + usize::from(st.current.is_some()),
                    )
                };
                let mut v = vec!["退出后不会再弹出任何提醒，需要重新打开应用才恢复。".to_string()];
                if running {
                    v.push("正在进行的专注计时会被中断。".into());
                }
                if pending > 0 {
                    v.push(format!("还有 {} 条提醒没有确认。", pending));
                }
                ("退出番茄时钟？".into(), v, "退出应用".into())
            }
            Confirm::Power => {
                let t = self.pending_power;
                let when = t
                    .map(|t| from_ts(t.at).format("%m-%d %H:%M").to_string())
                    .unwrap_or_else(|| "-".into());
                let name = t.map(|t| t.kind.name()).unwrap_or("关机");
                let left = t.map(|t| (t.at - to_ts(now())).max(0)).unwrap_or(0);
                (
                    format!("安排定时{name}？"),
                    vec![
                        format!("将在 {when} 自动{name}（约 {} 小时后）。", left / 3600),
                        "到点前可在设置里随时取消，系统也会再给 30 秒缓冲。".into(),
                        "请先保存好手头未保存的内容。".into(),
                    ],
                    format!("确认{name}"),
                )
            }
            Confirm::DeleteTask(_, ref name) => (
                "删除任务？".into(),
                vec![
                    format!("任务「{}」将被删除。", name),
                    "历史专注记录与统计不受影响。此操作无法撤销。".into(),
                ],
                "确认删除".into(),
            ),
        };

        egui::Area::new(egui::Id::new("confirm-card"))
            .order(egui::Order::Foreground)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                Frame::none()
                    .fill(p.card)
                    .stroke(Stroke::new(1.0f32, p.line))
                    .rounding(Rounding::same(14.0f32))
                    .inner_margin(egui::Margin::same(20.0))
                    .show(ui, |ui| {
                        ui.set_width(304.0);
                        ui.label(RichText::new(title).size(15.0).color(p.text).strong());
                        ui.add_space(8.0);
                        for line in lines {
                            ui.label(RichText::new(line).size(12.0).color(p.sub));
                            ui.add_space(3.0);
                        }
                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            if ghost(ui, &p, "取消", 92.0).clicked() {
                                act = Some(false);
                            }
                            ui.add_space(8.0);
                            if button(
                                ui,
                                &p,
                                &cta,
                                BtnStyle {
                                    fill: p.accent,
                                    text: Color32::WHITE,
                                    border: None,
                                },
                                116.0,
                            )
                            .clicked()
                            {
                                act = Some(true);
                            }
                        });
                    });
            });

        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            act = Some(false);
        }

        match act {
            Some(false) => self.confirm = None,
            Some(true) => {
                self.confirm = None;
                match kind {
                    Confirm::ClearStats => {
                        let mut st = self.core.lock();
                        st.sessions.clear();
                        st.toast("统计已清空");
                        st.dirty = true;
                    }
                    Confirm::Quit => {
                        self.core
                            .quit
                            .store(true, std::sync::atomic::Ordering::Relaxed);
                        self.core.save_now();
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    Confirm::DeleteTask(id, _) => {
                        let mut st = self.core.lock();
                        st.delete_task(&id);
                        st.toast("任务已删除");
                    }
                    Confirm::Power => {
                        if let Some(t) = self.pending_power.take() {
                            let mut st = self.core.lock();
                            st.power = Some(t);
                            st.dirty = true;
                            st.toast(format!(
                                "已安排 {}：{}",
                                t.kind.name(),
                                from_ts(t.at).format("%m-%d %H:%M")
                            ));
                        }
                    }
                }
            }
            None => {}
        }
    }

    /// 无边框窗口没有系统边框热区，自己判定鼠标是否落在四边/四角并接管拖拽。
    fn resize_edges(&mut self, ctx: &egui::Context) {
        use egui::{CursorIcon as C, ResizeDirection as D};
        if self.tray_mode || self.confirm.is_some() || self.form.open {
            return;
        }
        let Some(p) = ctx.input(|i| i.pointer.hover_pos()) else {
            return;
        };
        let sr = ctx.screen_rect();
        let m = 6.0;
        let (l, r, t, b) = (sr.left(), sr.right(), sr.top(), sr.bottom());
        let (on_l, on_r) = (p.x < l + m, p.x > r - m);
        let (on_t, on_b) = (p.y < t + m, p.y > b - m);
        let hit = match (on_l, on_r, on_t, on_b) {
            (true, _, true, _) => Some((D::NorthWest, C::ResizeNwSe)),
            (_, true, true, _) => Some((D::NorthEast, C::ResizeNeSw)),
            (true, _, _, true) => Some((D::SouthWest, C::ResizeNeSw)),
            (_, true, _, true) => Some((D::SouthEast, C::ResizeNwSe)),
            (true, _, _, _) => Some((D::West, C::ResizeHorizontal)),
            (_, true, _, _) => Some((D::East, C::ResizeHorizontal)),
            (_, _, true, _) => Some((D::North, C::ResizeVertical)),
            (_, _, _, true) => Some((D::South, C::ResizeVertical)),
            _ => None,
        };
        let Some((dir, icon)) = hit else { return };
        ctx.set_cursor_icon(icon);
        if ctx.input(|i| i.pointer.primary_pressed()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(dir));
        }
    }

    fn toast(&mut self, ctx: &egui::Context) {
        let txt = {
            let st = self.core.lock();
            st.toast.as_ref().map(|t| t.text.clone())
        };
        let Some(text) = txt else { return };
        let p = self.pal;
        egui::Area::new("toast-area".into())
            .anchor(Align2::CENTER_BOTTOM, [0.0, -24.0])
            .order(egui::Order::Foreground)
            .interactable(false)
            .show(ctx, |ui| {
                Frame::none()
                    .fill(if p.dark {
                        Color32::from_rgb(0x2A, 0x32, 0x2E)
                    } else {
                        Color32::from_rgb(0x2A, 0x32, 0x2E)
                    })
                    .rounding(Rounding::same(10.0f32))
                    .inner_margin(egui::Margin::symmetric(16.0, 10.0))
                    .show(ui, |ui| {
                        ui.label(RichText::new(text).size(12.5).color(Color32::WHITE));
                    });
            });
    }
}

// ============================ 小部件 ============================

fn stat_block(ui: &mut egui::Ui, p: &Palette, value: &str, label: &str, color: Color32) {
    ui.vertical(|ui| {
        ui.label(RichText::new(value).size(24.0).color(color).strong());
        ui.label(RichText::new(label).size(11.0).color(p.faint));
    });
}

fn upcoming_row(ui: &mut egui::Ui, p: &Palette, title: &str, next: &str, color: Color32) {
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(egui::vec2(6.0, 6.0), Sense::hover());
        ui.painter()
            .circle_filled(r.center(), 3.0, color.gamma_multiply(0.75));
        ui.label(RichText::new(title).size(12.5).color(p.text));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(RichText::new(next).size(11.5).color(p.sub));
        });
    });
    ui.add_space(2.0);
}

fn kpi_card(ui: &mut egui::Ui, p: &Palette, w: f32, value: &str, label: &str, color: Color32) {
    theme::card_frame(p).show(ui, |ui| {
        ui.set_width(w - 32.0);
        ui.vertical(|ui| {
            ui.label(RichText::new(value).size(26.0).color(color).strong());
            ui.add_space(1.0);
            ui.label(RichText::new(label).size(11.5).color(p.faint));
        });
    });
}

fn mini_icon(ui: &mut egui::Ui, p: &Palette, text: &str, danger: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(30.0, 26.0), Sense::click());
    if resp.hovered() {
        ui.painter().rect_filled(
            rect,
            Rounding::same(8.0f32),
            if danger { p.accent_soft } else { p.inset },
        );
    }
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(12.0),
        if resp.hovered() { p.accent } else { p.sub },
    );
    resp.clicked()
}

fn field_label(ui: &mut egui::Ui, p: &Palette, text: &str) {
    ui.label(RichText::new(text).size(12.0).color(p.sub));
    ui.add_space(3.0);
}

// ---------------- 日期 / 时间选择组件 ----------------
// egui 0.29 无内置日期选择器，这里用自带 popup 手绘一个轻量日历/时钟，
// 避免引入 egui_extras 增大绿色版体积。点触发器展开面板，选中即写回表单。

/// 选择器触发器：带下拉箭头的输入框样式按钮，宽度为当前可用宽度。
fn picker_trigger(ui: &mut egui::Ui, p: &Palette, text: &str) -> egui::Response {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, 32.0), Sense::click());
    let fill = if resp.hovered() { p.line } else { p.inset };
    ui.painter().rect_filled(rect, Rounding::same(9.0), fill);
    ui.painter()
        .rect_stroke(rect, Rounding::same(9.0), Stroke::new(1.0f32, p.line));
    ui.painter().text(
        egui::pos2(rect.left() + 10.0, rect.center().y),
        Align2::LEFT_CENTER,
        text,
        FontId::proportional(13.0),
        p.text,
    );
    let c = egui::pos2(rect.right() - 14.0, rect.center().y);
    ui.painter().add(egui::Shape::convex_polygon(
        vec![
            egui::pos2(c.x - 4.0, c.y - 1.5),
            egui::pos2(c.x + 4.0, c.y - 1.5),
            egui::pos2(c.x, c.y + 2.5),
        ],
        p.sub,
        Stroke::NONE,
    ));
    resp
}

/// 日历里的一个小方格（日期数字）。
fn cal_cell(ui: &mut egui::Ui, p: &Palette, text: String, selected: bool, is_today: bool) -> bool {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(30.0, 27.0), Sense::click());
    let fill = if selected {
        p.accent
    } else if resp.hovered() {
        p.line
    } else if is_today {
        p.accent_soft
    } else {
        Color32::TRANSPARENT
    };
    if fill != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, Rounding::same(7.0), fill);
    }
    let col = if selected {
        Color32::WHITE
    } else if is_today {
        p.accent
    } else {
        p.text
    };
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(12.0),
        col,
    );
    resp.clicked()
}

/// 日期选择：显示「YYYY-MM-DD 周X」，点击弹出月历，可翻月、点日期选中。
fn date_select(ui: &mut egui::Ui, p: &Palette, y: &mut i32, m: &mut u32, d: &mut u32) {
    use chrono::{Datelike, NaiveDate};
    let popup_id = ui.make_persistent_id("form-date-popup");
    let ym_id = popup_id.with("ym");
    let picked = NaiveDate::from_ymd_opt(*y, *m, (*d).clamp(1, 31))
        .unwrap_or_else(|| NaiveDate::from_ymd_opt(2026, 1, 1).unwrap());
    let label = format!(
        "{}  {}",
        picked.format("%Y-%m-%d"),
        weekday_name(picked.weekday().num_days_from_monday())
    );
    let resp = picker_trigger(ui, p, &label);
    if resp.clicked() {
        ui.memory_mut(|mem| {
            mem.data.insert_temp(ym_id, (*y, *m));
            mem.toggle_popup(popup_id);
        });
    }
    egui::popup::popup_below_widget(
        ui,
        popup_id,
        &resp,
        egui::popup::PopupCloseBehavior::CloseOnClickOutside,
        |ui| {
            ui.set_min_width(252.0);
            let (yy, mm) = ui
                .memory(|mem| mem.data.get_temp::<(i32, u32)>(ym_id))
                .unwrap_or((*y, *m));
            let shift = |dy: i32| {
                let total = yy * 12 + (mm as i32 - 1) + dy;
                (total.div_euclid(12), total.rem_euclid(12) as u32 + 1)
            };
            // 年月导航（「今天」快速回到当月）
            ui.horizontal(|ui| {
                if ui.button("‹").clicked() {
                    let (ny, nm) = shift(-1);
                    ui.memory_mut(|mem| mem.data.insert_temp(ym_id, (ny, nm)));
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    ui.label(
                        RichText::new(format!("{} 年 {} 月", yy, mm))
                            .size(13.0)
                            .color(p.text),
                    );
                });
                if ui.button("›").clicked() {
                    let (ny, nm) = shift(1);
                    ui.memory_mut(|mem| mem.data.insert_temp(ym_id, (ny, nm)));
                }
                if ui.button("今天").clicked() {
                    let t = chrono::Local::now().naive_local().date();
                    ui.memory_mut(|mem| {
                        mem.data.insert_temp(ym_id, (t.year(), t.month()));
                    });
                }
            });
            ui.add_space(4.0);
            // 星期表头
            ui.horizontal(|ui| {
                for i in 0..7 {
                    ui.allocate_ui_with_layout(
                        egui::vec2(30.0, 20.0),
                        Layout::centered_and_justified(egui::Direction::TopDown),
                        |ui| {
                            ui.label(RichText::new(weekday_short(i)).size(11.0).color(p.faint));
                        },
                    );
                }
            });
            // 日期格子
            let first = NaiveDate::from_ymd_opt(yy, mm, 1)
                .unwrap_or_else(|| NaiveDate::from_ymd_opt(2026, 1, 1).unwrap());
            let (ny, nm) = if mm == 12 { (yy + 1, 1) } else { (yy, mm + 1) };
            let days = NaiveDate::from_ymd_opt(ny, nm, 1)
                .map(|n| (n - first).num_days() as u32)
                .unwrap_or(30);
            let offset = first.weekday().num_days_from_monday() as usize;
            let today = chrono::Local::now().naive_local().date();
            let mut picked_day: Option<u32> = None;
            egui::Grid::new(popup_id.with("grid"))
                .spacing(egui::vec2(0.0, 2.0))
                .show(ui, |ui| {
                    for _ in 0..offset {
                        ui.allocate_exact_size(egui::vec2(30.0, 27.0), Sense::hover());
                    }
                    for day in 1..=days {
                        let sel = yy == *y && mm == *m && day == *d;
                        let td = NaiveDate::from_ymd_opt(yy, mm, day)
                            .map(|dt| dt == today)
                            .unwrap_or(false);
                        if cal_cell(ui, p, day.to_string(), sel, td) {
                            picked_day = Some(day);
                        }
                        if (offset + day as usize) % 7 == 0 {
                            ui.end_row();
                        }
                    }
                });
            if let Some(day) = picked_day {
                *y = yy;
                *m = mm;
                *d = day;
                ui.memory_mut(|mem| mem.close_popup());
            }
        },
    );
}

/// 时间选择：显示「HH:MM」，点击弹出 hour/minute 网格，分钟另有精调。
fn time_select(ui: &mut egui::Ui, p: &Palette, hh: &mut u32, mm: &mut u32) {
    let popup_id = ui.make_persistent_id("form-time-popup");
    let label = format!("{:02}:{:02}", (*hh).min(23), (*mm).min(59));
    let resp = picker_trigger(ui, p, &label);
    if resp.clicked() {
        ui.memory_mut(|mem| mem.toggle_popup(popup_id));
    }
    egui::popup::popup_below_widget(
        ui,
        popup_id,
        &resp,
        egui::popup::PopupCloseBehavior::CloseOnClickOutside,
        |ui| {
            ui.set_min_width(252.0);
            ui.label(RichText::new("小时").size(11.5).color(p.faint));
            let mut pick_h: Option<u32> = None;
            let mut pick_m: Option<u32> = None;
            egui::Grid::new(popup_id.with("hgrid"))
                .spacing(egui::vec2(2.0, 2.0))
                .show(ui, |ui| {
                    for h in 0..24u32 {
                        let sel = h == *hh;
                        let (rect, r) =
                            ui.allocate_exact_size(egui::vec2(34.0, 24.0), Sense::click());
                        ui.painter().rect_filled(
                            rect,
                            Rounding::same(6.0),
                            if sel {
                                p.accent
                            } else if r.hovered() {
                                p.line
                            } else {
                                p.inset
                            },
                        );
                        ui.painter().text(
                            rect.center(),
                            Align2::CENTER_CENTER,
                            format!("{:02}", h),
                            FontId::proportional(11.5),
                            if sel { Color32::WHITE } else { p.text },
                        );
                        if r.clicked() {
                            pick_h = Some(h);
                        }
                        if h % 6 == 5 {
                            ui.end_row();
                        }
                    }
                });
            ui.add_space(4.0);
            ui.label(
                RichText::new("分钟（点选或精调）")
                    .size(11.5)
                    .color(p.faint),
            );
            egui::Grid::new(popup_id.with("mgrid"))
                .spacing(egui::vec2(2.0, 2.0))
                .show(ui, |ui| {
                    for m in (0..60u32).step_by(5) {
                        let sel = m == *mm;
                        let (rect, r) =
                            ui.allocate_exact_size(egui::vec2(38.0, 24.0), Sense::click());
                        ui.painter().rect_filled(
                            rect,
                            Rounding::same(6.0),
                            if sel {
                                p.accent
                            } else if r.hovered() {
                                p.line
                            } else {
                                p.inset
                            },
                        );
                        ui.painter().text(
                            rect.center(),
                            Align2::CENTER_CENTER,
                            format!("{:02}", m),
                            FontId::proportional(11.5),
                            if sel { Color32::WHITE } else { p.text },
                        );
                        if r.clicked() {
                            pick_m = Some(m);
                        }
                        if m % 30 == 25 {
                            ui.end_row();
                        }
                    }
                });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("精调").size(11.5).color(p.faint));
                ui.add(egui::DragValue::new(mm).range(0..=59));
            });
            if let Some(h) = pick_h {
                *hh = h;
            }
            if let Some(m) = pick_m {
                *mm = m;
            }
        },
    );
}

fn num_row(
    ui: &mut egui::Ui,
    p: &Palette,
    label: &str,
    v: &mut u32,
    min: u32,
    max: u32,
    unit: &str,
) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(12.5).color(p.sub));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(RichText::new(unit).size(11.5).color(p.faint));
            ui.add(egui::DragValue::new(v).range(min..=max).speed(0.2));
        });
    });
    ui.add_space(2.0);
}

fn bool_row(ui: &mut egui::Ui, p: &Palette, label: &str, v: &mut bool) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(12.5).color(p.sub));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            changed = toggle(ui, p, v);
        });
    });
    ui.add_space(2.0);
    changed
}

// ============================ 桌面强提醒窗口 ============================

// 卡片内边距 / 图标徽标边长 / 按钮高度（窗口尺寸固定，直接用绝对数值排版）
const NPAD: f32 = 18.0;
const NBADGE: f32 = 32.0;
const NBTN_H: f32 = 30.0;
/// 卡片高度固定为两行正文的档位；一行内容时多出的空间并入底部留白
const NOTIFY_H2: f32 = 192.0;
const NOTIFY_W: f32 = 384.0;
/// 多条提醒堆叠时，卡片之间的间隙
const NOTIFY_GAP: f32 = 12.0;

/// 提醒窗口高度：n 条依次向上堆叠，底部贴任务栏。
/// 空窗口给一张卡片的高度（平时移到屏幕外，看不见）。
fn notify_window_height(count: usize) -> f32 {
    if count == 0 {
        return NOTIFY_H2;
    }
    count as f32 * NOTIFY_H2 + (count.saturating_sub(1) as f32) * NOTIFY_GAP
}

/// 调试钩子：按 `POMODORO_DEBUG_NOTIFY=focus|break|remind` 造一条假提醒，
/// 用来核对卡片样式；正常运行时环境变量不存在，恒为 None。
fn debug_notify() -> Option<Notify> {
    let k = std::env::var("POMODORO_DEBUG_NOTIFY").ok()?;
    let auto = k == "auto";
    let (kind, title, body) = match k.as_str() {
        "break" => (
            NotifyKind::BreakEnd,
            "休息结束",
            "休息结束，开始下一轮专注。",
        ),
        "remind" => (
            NotifyKind::Reminder,
            "提交本周周报给组长（含项目进展与风险项）",
            "本周周报还没交，记得带上进度截图和下周计划，顺便约一下下周的评审会时间。",
        ),
        "auto" => (
            NotifyKind::Reminder,
            "自动关闭测试",
            "这条提醒应在出现 3 秒后自动消失，无需手动点击。",
        ),
        _ => (
            NotifyKind::FocusEnd,
            "专注结束",
            "这一轮专注完成，去休息 5 分钟。",
        ),
    };
    let t = to_ts(now());
    Some(Notify {
        id: if auto { "debug-auto" } else { "debug-notify" }.into(),
        title: title.into(),
        body: body.into(),
        kind,
        fired_at: t,
        planned_at: t - 180,
        snooze_min: 5,
        repeat_sound: 0,
        sound: false,
        sound_played: true,
        auto_close_sec: if auto { 3 } else { 0 },
        sn: 1,
    })
}

/// 提醒卡片左侧的语义图标：完成打勾 / 继续播放 / 铃铛。
fn notify_glyph(painter: &egui::Painter, c: Pos2, kind: NotifyKind, col: Color32) {
    match kind {
        NotifyKind::FocusEnd => {
            painter.add(egui::Shape::line(
                vec![
                    egui::pos2(c.x - 6.0, c.y + 0.5),
                    egui::pos2(c.x - 1.5, c.y + 5.0),
                    egui::pos2(c.x + 6.5, c.y - 5.0),
                ],
                Stroke::new(2.2f32, col),
            ));
        }
        NotifyKind::BreakEnd => {
            painter.add(egui::Shape::convex_polygon(
                vec![
                    egui::pos2(c.x - 4.0, c.y - 6.5),
                    egui::pos2(c.x + 6.5, c.y),
                    egui::pos2(c.x - 4.0, c.y + 6.5),
                ],
                col,
                Stroke::NONE,
            ));
        }
        NotifyKind::Reminder => {
            // 铃铛：钟体（上圆下平）+ 底沿 + 铃舌
            painter.circle_filled(egui::pos2(c.x, c.y - 1.0), 5.2, col);
            painter.rect_filled(
                Rect::from_min_max(
                    egui::pos2(c.x - 5.2, c.y - 1.0),
                    egui::pos2(c.x + 5.2, c.y + 3.4),
                ),
                Rounding::ZERO,
                col,
            );
            painter.rect_filled(
                Rect::from_min_max(
                    egui::pos2(c.x - 7.0, c.y + 3.9),
                    egui::pos2(c.x + 7.0, c.y + 5.4),
                ),
                Rounding::same(0.7f32),
                col,
            );
            painter.circle_filled(egui::pos2(c.x, c.y + 7.6), 1.6, col);
        }
    }
}

/// 单行文本放不下时用「…」截断，返回最终要绘制的字符串。
fn elide_text(ctx: &egui::Context, s: &str, size: f32, max_w: f32) -> String {
    let width = |t: &str| -> f32 {
        ctx.fonts(|f| {
            f.layout_no_wrap(t.to_string(), FontId::proportional(size), Color32::WHITE)
                .size()
                .x
        })
    };
    if width(s) <= max_w {
        return s.to_string();
    }
    let chars: Vec<char> = s.chars().collect();
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi + 1) / 2;
        let t: String = chars[..mid].iter().collect();
        if width(&format!("{t}…")) <= max_w {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    if lo == 0 {
        "…".to_string()
    } else {
        format!("{}…", chars[..lo].iter().collect::<String>())
    }
}

/// 正文排版：超过两行就用「…」截断，返回最终文本与 galley。
fn wrap_two_lines(
    ctx: &egui::Context,
    text: &str,
    font: FontId,
    color: Color32,
    wrap_w: f32,
) -> (String, std::sync::Arc<egui::Galley>) {
    let mut g = ctx.fonts(|f| f.layout(text.to_string(), font.clone(), color, wrap_w));
    if g.rows.len() <= 2 {
        return (text.to_string(), g);
    }
    let chars: Vec<char> = text.chars().collect();
    let (mut lo, mut hi) = (0usize, chars.len());
    while lo < hi {
        let mid = (lo + hi + 1) / 2;
        let t: String = chars[..mid].iter().collect();
        let gg = ctx.fonts(|f| f.layout(format!("{t}…"), font.clone(), color, wrap_w));
        if gg.rows.len() <= 2 {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let cut = format!("{}…", chars[..lo].iter().collect::<String>());
    g = ctx.fonts(|f| f.layout(cut.clone(), font, color, wrap_w));
    (cut, g)
}

fn draw_notify(ctx: &egui::Context, core: &Arc<Core>, w: f32, h: f32, visible: usize) {
    let p = {
        let st = core.lock();
        if st.settings.dark {
            theme::dark()
        } else {
            theme::light()
        }
    };
    let off_screen = egui::pos2(-30000.0, -30000.0);
    let (cur_pos, cur_inner) = ctx.input(|i| {
        (
            i.viewport().outer_rect.map(|r| r.min),
            i.viewport().inner_rect.map(|r| r.size()),
        )
    });
    let monitor = ctx
        .input(|i| i.viewport().monitor_size)
        .unwrap_or(egui::vec2(1920.0, 1080.0));
    // 窗口高度已按 count 设定，底部固定贴任务栏上方，条数变化时只往上长。
    let target = egui::pos2(
        (monitor.x - w - 24.0).max(0.0),
        (monitor.y - h - 56.0).max(0.0),
    );
    let mut list = core.lock().pending_notices();
    // 只画屏幕装得下的条数，超出的留在 core 队列里（关掉前面的会补上来）。
    if list.len() > visible {
        list.truncate(visible);
    }
    static LAST_N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(usize::MAX);
    let n_now = list.len();
    if LAST_N.swap(n_now, std::sync::atomic::Ordering::Relaxed) != n_now {
        core::dbg_log(&format!("[notify] 待显示条数 -> {n_now}, 窗口 h={h}"));
    }
    if list.is_empty() {
        if cur_pos.map(|p| p.x > -10000.0).unwrap_or(false) {
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(off_screen));
        }
        // 调试钩子：被关掉后自动再弹一条，便于反复核对样式
        if let Some(n) = debug_notify() {
            core.lock().push_notify(n);
            core.repaint();
        }
        return;
    }
    // builder 的 with_inner_size 只在窗口首次创建时生效；条数变化后必须显式改尺寸。
    // 高度不匹配时先改尺寸再挪位置，避免"位置对了但窗口还是旧高度"导致卡片被裁切。
    let size_ok = cur_inner
        .map(|s| (s.x - w).abs() < 2.0 && (s.y - h).abs() < 2.0)
        .unwrap_or(false);
    if !size_ok {
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(w, h)));
    }
    if cur_pos
        .map(|p| p.x < -10000.0 || (p - target).length() > 6.0)
        .unwrap_or(true)
    {
        ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(target));
    }
    if ctx.input(|i| i.viewport().close_requested()) {
        core::dbg_log(&format!("[notify] close_requested, 清掉 {n_now} 条"));
        let mut st = core.lock();
        st.dismiss_all();
        drop(st);
        core::stop_sound();
        core.repaint();
        return;
    }

    // 多条依次向上堆叠：i=0（current，最新）贴底，队列里的老提醒往上排。
    // 每张卡片占满窗口宽度，卡片之间留 NOTIFY_GAP。
    let n = list.len();
    egui::CentralPanel::default()
        .frame(Frame::none().fill(p.card))
        .show(ctx, |ui| {
            for (i, note) in list.iter().enumerate() {
                let top = (n - 1 - i) as f32 * (NOTIFY_H2 + NOTIFY_GAP);
                let card =
                    egui::Rect::from_min_size(egui::pos2(0.0, top), egui::vec2(w, NOTIFY_H2));
                draw_notify_card(ui, &p, core, note, card, i);
            }
        });
    ctx.request_repaint_after(std::time::Duration::from_millis(500));
}

/// 画单张提醒卡片。`card` 是它在提醒窗口内的矩形（绝对坐标）。
/// `idx` 参与 egui 交互 id，保证多条提醒的按钮互不串位。
fn draw_notify_card(
    ui: &mut egui::Ui,
    p: &Palette,
    core: &Arc<Core>,
    n: &Notify,
    card: egui::Rect,
    _idx: usize,
) {
    let ctx = ui.ctx();
    let w = card.width();
    // 正文按卡片宽度排版，最多两行，超出省略
    let body_font = FontId::proportional(12.5);
    let (_, body) = wrap_two_lines(ctx, &n.body, body_font.clone(), p.sub, w - NPAD * 2.0);

    let accent = match n.kind {
        NotifyKind::FocusEnd => p.green,
        NotifyKind::BreakEnd => p.accent,
        NotifyKind::Reminder => p.accent,
    };
    let soft = match n.kind {
        NotifyKind::FocusEnd => p.green_soft,
        _ => p.accent_soft,
    };
    // 交互 id 用通知 id：每条提醒唯一，关闭其中一条不会让其它卡片的按钮串位。
    let iid = egui::Id::new(&n.id);

    // 卡片尺寸固定，全部绝对定位：比嵌套 layout 更可控，
    // 也不会出现「色条高度写死、折叠后留白乱跳」这类问题。
    // 用一个独立的 Area 覆盖到 card 区域，避免嵌套 CentralPanel。
    {
        let painter = ui.painter().clone();
        let r = card;

        // ---- 图标徽标：矢量图形表达语义，不依赖字体 ----
        let badge = Rect::from_min_size(
            egui::pos2(r.left() + NPAD, r.top() + NPAD),
            egui::vec2(NBADGE, NBADGE),
        );
        painter.rect_filled(badge, Rounding::same(10.0f32), soft);
        notify_glyph(&painter, badge.center(), n.kind.clone(), accent);

        // ---- 右上角关闭 ----
        let close = Rect::from_min_size(
            egui::pos2(r.right() - NPAD - 20.0, r.top() + NPAD - 2.0),
            egui::vec2(20.0, 20.0),
        );
        let close_resp = ui.interact(close, iid.with("close"), Sense::click());
        if close_resp.hovered() {
            painter.rect_filled(close, Rounding::same(6.0f32), p.line);
        }
        let cc = close.center();
        let xs = Stroke::new(1.5f32, if close_resp.hovered() { p.text } else { p.sub });
        painter.line_segment(
            [
                egui::pos2(cc.x - 4.2, cc.y - 4.2),
                egui::pos2(cc.x + 4.2, cc.y + 4.2),
            ],
            xs,
        );
        painter.line_segment(
            [
                egui::pos2(cc.x - 4.2, cc.y + 4.2),
                egui::pos2(cc.x + 4.2, cc.y - 4.2),
            ],
            xs,
        );

        // ---- 标题（单行，超长省略） ----
        let title_x = badge.right() + 11.0;
        let title = elide_text(ctx, &n.title, 19.0, close.left() - 10.0 - title_x);
        painter.text(
            egui::pos2(title_x, badge.center().y),
            Align2::LEFT_CENTER,
            title,
            FontId::proportional(19.0),
            p.text,
        );

        // ---- 正文（最多两行，超出省略） ----
        let body_x = r.left() + NPAD;
        let body_y = badge.bottom() + 12.0;
        painter.galley(egui::pos2(body_x, body_y), body.clone(), p.sub);

        // ---- 元信息：到点时刻 + 延迟（弱化，不抢标题） ----
        let meta_y = body_y + body.size().y + 7.0;
        let stamp = from_ts(n.planned_at).format("%H:%M").to_string();
        let meta_font = FontId::proportional(11.0);
        let lead = match n.kind {
            NotifyKind::FocusEnd => "专注结束于",
            NotifyKind::BreakEnd => "休息结束于",
            NotifyKind::Reminder => "到点",
        };
        let g1 =
            ui.fonts(|f| f.layout_no_wrap(format!("{lead} {stamp}"), meta_font.clone(), p.faint));
        painter.galley(egui::pos2(body_x, meta_y), g1.clone(), p.faint);
        let meta_bottom = meta_y + g1.size().y;
        if n.delay_min() > 0 {
            let g2 = ui.fonts(|f| {
                f.layout_no_wrap(
                    format!("·  延迟 {} 分钟", n.delay_min()),
                    meta_font.clone(),
                    p.amber,
                )
            });
            painter.galley(egui::pos2(body_x + g1.size().x + 8.0, meta_y), g2, p.amber);
        }

        // ---- 分隔线 + 底部操作区（右对齐，对话框惯例） ----
        let btn_y = r.bottom() - NPAD - NBTN_H;
        // 分隔线归入底部操作区：离按钮近、离正文远，视觉上才是一个完整的 footer
        let div_y = (btn_y - 14.0).max(meta_bottom + 8.0);
        painter.line_segment(
            [
                egui::pos2(r.left() + NPAD, div_y),
                egui::pos2(r.right() - NPAD, div_y),
            ],
            Stroke::new(1.0f32, p.line),
        );

        let ok = Rect::from_min_size(
            egui::pos2(r.right() - NPAD - 94.0, btn_y),
            egui::vec2(94.0, NBTN_H),
        );
        let later = Rect::from_min_size(
            egui::pos2(ok.left() - 8.0 - 108.0, btn_y),
            egui::vec2(108.0, NBTN_H),
        );

        let ok_resp = ui.interact(ok, iid.with("ok"), Sense::click());
        let mut ok_fill = p.accent;
        if ok_resp.hovered() {
            ok_fill = if p.dark {
                ok_fill.gamma_multiply(1.12)
            } else {
                ok_fill.gamma_multiply(0.95)
            };
        }
        painter.rect_filled(ok, Rounding::same(9.0f32), ok_fill);
        painter.text(
            ok.center(),
            Align2::CENTER_CENTER,
            "我已知晓",
            FontId::proportional(12.5),
            Color32::WHITE,
        );

        let later_resp = ui.interact(later, iid.with("later"), Sense::click());
        painter.rect_filled(later, Rounding::same(9.0f32), p.inset);
        painter.rect_stroke(
            later,
            Rounding::same(9.0f32),
            Stroke::new(
                1.0f32,
                if later_resp.hovered() {
                    p.faint
                } else {
                    p.line
                },
            ),
        );
        painter.text(
            later.center(),
            Align2::CENTER_CENTER,
            format!("稍后 {} 分钟", n.snooze_min.max(1)),
            FontId::proportional(12.5),
            p.text,
        );

        if ok_resp.clicked() || close_resp.clicked() {
            core.lock().dismiss_by_id(&n.id);
            core::stop_sound();
            core.repaint();
        } else if later_resp.clicked() {
            core.lock().snooze_by_id(&n.id);
            core::stop_sound();
            core.repaint();
        }
    }
}

// ---------- 当日天气（标题栏） ----------

/// 标题栏天气块的展示内容。
#[derive(Clone)]
struct WeatherView {
    kind: Kind,
    /// 短地名，如「北京」
    place: String,
    temp: String,
    desc: String,
    ok: bool,
    // 以下给天气卡片用
    /// 完整地名，如「北京 · 北京市 · 中国」
    full: String,
    high: Option<f32>,
    low: Option<f32>,
    wind: Option<f32>,
    night: bool,
    obs: String,
    updated: Option<String>,
    loading: bool,
    err: Option<String>,
}

/// 天气块各段的横向位置，测量与绘制共用，保证两者一致。
struct WeatherLayout {
    w: f32,
    place_x: f32,
    temp_x: f32,
    desc_x: f32,
    has_place: bool,
    has_temp: bool,
    has_desc: bool,
}

const WB_PAD: f32 = 10.0;
const WB_ICON: f32 = 16.0;
const WB_GAP: f32 = 6.0;
const WB_PLACE: f32 = 11.5;
const WB_TEMP: f32 = 12.5;
const WB_DESC: f32 = 11.5;

/// 天气卡片里的一行「左标签 · 右值」。
fn wkv(ui: &mut egui::Ui, p: &Palette, k: &str, val: String) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(k).size(11.5).color(p.faint));
        // 固定行高，避免 right_to_left 布局把行撑到整个可用高度
        let w = ui.available_width();
        ui.allocate_ui_with_layout(
            egui::vec2(w, 18.0),
            Layout::right_to_left(Align::Center),
            |ui| {
                ui.label(RichText::new(val).size(12.0).color(p.text));
            },
        );
    });
    ui.add_space(1.0);
}

fn weather_text_w(ui: &egui::Ui, text: &str, size: f32) -> f32 {
    ui.fonts(|f| {
        f.layout_no_wrap(text.to_string(), FontId::proportional(size), Color32::GRAY)
            .size()
            .x
    })
}

fn weather_measure(ui: &egui::Ui, v: &WeatherView) -> WeatherLayout {
    let has_place = !v.place.is_empty();
    let has_temp = !v.temp.is_empty();
    let has_desc = !v.desc.is_empty();

    let place_x = WB_PAD + WB_ICON + WB_GAP;
    let place_w = if has_place {
        weather_text_w(ui, &v.place, WB_PLACE)
    } else {
        0.0
    };
    let temp_x = if has_place {
        place_x + place_w + WB_GAP
    } else {
        place_x
    };
    let temp_w = if has_temp {
        weather_text_w(ui, &v.temp, WB_TEMP)
    } else {
        0.0
    };
    let desc_x = if has_temp {
        temp_x + temp_w + WB_GAP
    } else {
        temp_x
    };
    let desc_w = if has_desc {
        weather_text_w(ui, &v.desc, WB_DESC)
    } else {
        0.0
    };
    WeatherLayout {
        w: desc_x + desc_w + WB_PAD,
        place_x,
        temp_x,
        desc_x,
        has_place,
        has_temp,
        has_desc,
    }
}

fn weather_view(core: &Arc<Core>) -> WeatherView {
    let (data, loading, error, updated) = {
        let s = core.weather.lock().unwrap_or_else(|e| e.into_inner());
        (
            s.data.clone(),
            s.loading,
            s.error.clone(),
            s.updated.clone(),
        )
    };

    match data {
        Some(w) => WeatherView {
            kind: w.kind,
            place: w.coord.place.clone(),
            temp: format!("{}°", w.temp.round() as i32),
            desc: w.desc.to_string(),
            ok: true,
            full: w.coord.full.clone(),
            high: Some(w.high),
            low: Some(w.low),
            wind: Some(w.wind),
            night: !w.is_day,
            obs: w.obs.clone(),
            updated,
            loading,
            err: error,
        },
        None => WeatherView {
            kind: Kind::Cloud,
            place: String::new(),
            temp: String::new(),
            desc: if loading {
                "天气加载中…".to_string()
            } else {
                "天气不可用".to_string()
            },
            ok: false,
            full: String::new(),
            high: None,
            low: None,
            wind: None,
            night: false,
            obs: String::new(),
            updated,
            loading,
            err: error,
        },
    }
}

/// 绘制标题栏天气块。`open` 为卡片是否展开（展开时保持选中底色）。
fn weather_paint(
    ui: &mut egui::Ui,
    p: &Palette,
    v: &WeatherView,
    lay: &WeatherLayout,
    open: bool,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(lay.w, 26.0), Sense::click());
    let cy = rect.center().y;

    if resp.hovered() || open {
        ui.painter()
            .rect_filled(rect, Rounding::same(8.0f32), p.inset);
    }

    let icon_rect = Rect::from_min_size(
        egui::pos2(rect.left() + WB_PAD, cy - WB_ICON * 0.5),
        egui::vec2(WB_ICON, WB_ICON),
    );
    draw_weather_icon(ui.painter(), icon_rect, v.kind, p, v.ok);

    if lay.has_place {
        ui.painter().text(
            egui::pos2(rect.left() + lay.place_x, cy),
            Align2::LEFT_CENTER,
            &v.place,
            FontId::proportional(WB_PLACE),
            p.sub,
        );
    }
    if lay.has_temp {
        ui.painter().text(
            egui::pos2(rect.left() + lay.temp_x, cy),
            Align2::LEFT_CENTER,
            &v.temp,
            FontId::proportional(WB_TEMP),
            p.text,
        );
    }
    if lay.has_desc {
        ui.painter().text(
            egui::pos2(rect.left() + lay.desc_x, cy),
            Align2::LEFT_CENTER,
            &v.desc,
            FontId::proportional(WB_DESC),
            if v.ok { p.sub } else { p.faint },
        );
    }

    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// 按天气现象绘制矢量小图标（不依赖字体，避免缺字变方块）。
fn draw_weather_icon(painter: &egui::Painter, rect: Rect, kind: Kind, p: &Palette, vivid: bool) {
    let c = rect.center();
    let cloud = if vivid { p.sub } else { p.faint };
    let sun = if vivid { p.amber } else { p.faint };
    let rain = if vivid {
        Color32::from_rgb(0x4F, 0x93, 0xC8)
    } else {
        p.faint
    };
    let snow = if vivid { p.text } else { p.faint };

    match kind {
        Kind::Sun => draw_sun(painter, c, 6.0, sun),
        Kind::SunCloud => {
            draw_sun(painter, egui::pos2(c.x - 3.6, c.y - 3.2), 4.4, sun);
            draw_cloud(painter, egui::pos2(c.x + 1.8, c.y + 2.8), 5.0, cloud);
        }
        Kind::Cloud => draw_cloud(painter, c, 6.0, cloud),
        Kind::Fog => {
            draw_cloud(painter, egui::pos2(c.x, c.y - 2.0), 5.4, cloud);
            for k in 0..2 {
                let y = c.y + 4.4 + k as f32 * 3.0;
                painter.line_segment(
                    [egui::pos2(c.x - 5.0, y), egui::pos2(c.x + 5.0, y)],
                    Stroke::new(1.2f32, cloud),
                );
            }
        }
        Kind::Rain => {
            draw_cloud(painter, egui::pos2(c.x, c.y - 2.6), 5.2, cloud);
            for k in 0..2 {
                let x = c.x - 2.4 + k as f32 * 5.0;
                painter.line_segment(
                    [
                        egui::pos2(x + 0.9, c.y + 3.2),
                        egui::pos2(x - 0.3, c.y + 6.6),
                    ],
                    Stroke::new(1.3f32, rain),
                );
            }
        }
        Kind::Snow => {
            draw_cloud(painter, egui::pos2(c.x, c.y - 2.6), 5.2, cloud);
            for k in 0..2 {
                let x = c.x - 2.4 + k as f32 * 5.0;
                let y = c.y + 5.0;
                painter.line_segment(
                    [egui::pos2(x - 1.3, y), egui::pos2(x + 1.3, y)],
                    Stroke::new(1.2f32, snow),
                );
                painter.line_segment(
                    [egui::pos2(x, y - 1.3), egui::pos2(x, y + 1.3)],
                    Stroke::new(1.2f32, snow),
                );
            }
        }
        Kind::Thunder => {
            draw_cloud(painter, egui::pos2(c.x, c.y - 2.6), 5.2, cloud);
            let bolt = vec![
                egui::pos2(c.x + 1.4, c.y + 2.6),
                egui::pos2(c.x - 1.6, c.y + 5.6),
                egui::pos2(c.x + 0.2, c.y + 5.6),
                egui::pos2(c.x - 1.2, c.y + 7.8),
                egui::pos2(c.x + 2.6, c.y + 4.2),
                egui::pos2(c.x + 0.7, c.y + 4.2),
            ];
            painter.add(egui::Shape::convex_polygon(
                bolt,
                if vivid { p.amber } else { p.faint },
                Stroke::NONE,
            ));
        }
    }
}

fn draw_sun(painter: &egui::Painter, c: Pos2, r: f32, col: Color32) {
    painter.circle_filled(c, r * 0.56, col);
    for i in 0..8 {
        let a = i as f32 * std::f32::consts::PI / 4.0;
        let (s, n) = (a.sin(), a.cos());
        painter.line_segment(
            [
                egui::pos2(c.x + n * r * 1.00, c.y + s * r * 1.00),
                egui::pos2(c.x + n * r * 1.34, c.y + s * r * 1.34),
            ],
            Stroke::new(1.1f32, col),
        );
    }
}

fn draw_cloud(painter: &egui::Painter, c: Pos2, s: f32, col: Color32) {
    painter.circle_filled(egui::pos2(c.x - s * 0.62, c.y + s * 0.10), s * 0.50, col);
    painter.circle_filled(egui::pos2(c.x + s * 0.08, c.y - s * 0.24), s * 0.62, col);
    painter.circle_filled(egui::pos2(c.x + s * 0.70, c.y + s * 0.12), s * 0.42, col);
    painter.rect_filled(
        Rect::from_min_max(
            egui::pos2(c.x - s * 0.62, c.y + s * 0.04),
            egui::pos2(c.x + s * 0.70, c.y + s * 0.44),
        ),
        Rounding::same(s * 0.22),
        col,
    );
}
