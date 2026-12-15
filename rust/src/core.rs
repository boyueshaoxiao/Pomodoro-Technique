//! 运行时核心：共享状态、调度线程、提示音。
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crate::model::*;
use crate::store;

/// 诊断日志：把关键步骤追加到 `POMODORO_LOG` 指定的文件。
/// 未设置环境变量时函数只做一次 getenv，可以留在正式版里。
pub fn dbg_log(msg: &str) {
    if let Ok(p) = std::env::var("POMODORO_LOG") {
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&p)
        {
            use std::io::Write;
            let ts = chrono::Local::now().format("%H:%M:%S%.3f");
            let _ = writeln!(f, "{} {}", ts, msg);
        }
    }
}

/// 构建时间戳：直接读 exe 自身的修改时间。
/// 免安装版的"版本对不对"最容易搞错（旧进程还在托盘里跑），
/// 把它显示在托盘菜单里，用户一眼就能确认自己点的是不是新版本。
pub fn build_stamp() -> String {
    let mtime = std::env::current_exe()
        .and_then(|p| std::fs::metadata(p))
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64);
    let Some(secs) = mtime else {
        return "未知".into();
    };
    match chrono::DateTime::from_timestamp(secs, 0) {
        Some(dt) => dt
            .with_timezone(&chrono::Local)
            .format("%m-%d %H:%M")
            .to_string(),
        None => "未知".into(),
    }
}

/// 「显示主窗口」跨进程事件：后启动的实例只需 SetEvent 一下，
/// 已在运行的实例就会把窗口唤起来——避免"我又双击了一次但还是没反应"。
const SHOW_EVENT_NAME: &str = "Local\\PomodoroDesktop.Show";

static SHOW_EVENT: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

#[cfg(windows)]
fn wide(s: &str) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    std::ffi::OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

/// 主实例调用：创建自动复位的命名事件，供后续实例 SetEvent。
#[cfg(windows)]
pub fn ensure_show_event() -> bool {
    use windows_sys::Win32::System::Threading::CreateEventW;
    let n = wide(SHOW_EVENT_NAME);
    unsafe {
        let h = CreateEventW(std::ptr::null(), 0, 0, n.as_ptr());
        if h.is_null() {
            return false;
        }
        SHOW_EVENT.store(h as isize, Ordering::SeqCst);
        true
    }
}

/// 等待线程拿到的事件句柄（0 表示还没创建）。
#[cfg(windows)]
pub fn show_event_handle() -> isize {
    SHOW_EVENT.load(Ordering::SeqCst)
}

/// 第二个实例调用：通知已在运行的实例把窗口唤起来。
#[cfg(windows)]
pub fn signal_show_event() -> bool {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenEventW, SetEvent, EVENT_MODIFY_STATE};
    let n = wide(SHOW_EVENT_NAME);
    unsafe {
        let h = OpenEventW(EVENT_MODIFY_STATE, 0, n.as_ptr());
        if h.is_null() {
            return false;
        }
        let ok = SetEvent(h) != 0;
        CloseHandle(h);
        ok
    }
}

/// ===================== 开机自启动（HKCU Run） =====================
/// 免安装绿色版不需要管理员权限：写当前用户自己的 Run 项即可。
/// 值名固定，值数据为带引号的 exe 绝对路径 + `--autostart`（开机时静默收起到托盘）。
const RUN_VALUE_NAME: &str = "PomodoroDesktop.TomatoClock";

#[cfg(windows)]
fn run_key_path() -> Vec<u16> {
    wide(r"Software\Microsoft\Windows\CurrentVersion\Run")
}

/// 自启命令行：`"C:\...\番茄时钟.exe" --autostart`
/// 引号不能省：路径里常有空格（如 "Program Files"）；`--autostart` 让开机时不弹窗、直接进托盘。
#[cfg(windows)]
fn autostart_command() -> Result<Vec<u16>, String> {
    let exe = std::env::current_exe().map_err(|e| format!("无法定位程序路径：{e}"))?;
    let path = exe.to_string_lossy();
    let cmd = format!("\"{path}\" --autostart");
    Ok(cmd.encode_utf16().chain(std::iter::once(0)).collect())
}

/// 读取当前自启状态；返回 (是否已启用, 注册表里的命令行)。
#[cfg(windows)]
pub fn autostart_status() -> (bool, Option<String>) {
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY_CURRENT_USER, KEY_READ, REG_SZ,
    };
    let sub = run_key_path();
    unsafe {
        let mut hkey = std::ptr::null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, sub.as_ptr(), 0, KEY_READ, &mut hkey) != 0 {
            return (false, None);
        }
        let name = wide(RUN_VALUE_NAME);
        let mut ty = REG_SZ;
        let mut len = 0u32;
        // 第一次只取长度
        if RegQueryValueExW(
            hkey,
            name.as_ptr(),
            std::ptr::null(),
            &mut ty,
            std::ptr::null_mut(),
            &mut len,
        ) != 0
        {
            RegCloseKey(hkey);
            return (false, None);
        }
        let mut buf = vec![0u16; (len as usize / 2) + 2];
        let mut ty = REG_SZ;
        let ok = RegQueryValueExW(
            hkey,
            name.as_ptr(),
            std::ptr::null(),
            &mut ty,
            buf.as_mut_ptr() as *mut u8,
            &mut len,
        ) == 0;
        RegCloseKey(hkey);
        if !ok {
            return (false, None);
        }
        let text = String::from_utf16_lossy(&buf[..(len as usize / 2)]);
        (true, Some(text))
    }
}

/// 写入开机自启项。`enable=true` 新增/覆盖，`false` 删除。返回 Err(原因) 供 UI 提示。
#[cfg(windows)]
pub fn set_autostart(enable: bool) -> Result<(), String> {
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegSetValueExW, HKEY_CURRENT_USER,
        KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ,
    };
    let sub = run_key_path();
    unsafe {
        let mut hkey = std::ptr::null_mut();
        let rc = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            sub.as_ptr(),
            0,
            std::ptr::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            std::ptr::null(),
            &mut hkey,
            std::ptr::null_mut(),
        );
        if rc != 0 {
            return Err(format!("无法打开启动项（错误码 {rc}）"));
        }
        let name = wide(RUN_VALUE_NAME);
        let result = if enable {
            let cmd = autostart_command()?;
            let bytes = (cmd.len() * 2) as u32;
            let rc = RegSetValueExW(
                hkey,
                name.as_ptr(),
                0,
                REG_SZ,
                cmd.as_ptr() as *const u8,
                bytes,
            );
            if rc == 0 {
                Ok(())
            } else {
                Err(format!("写入启动项失败（错误码 {rc}）"))
            }
        } else {
            let rc = RegDeleteValueW(hkey, name.as_ptr());
            // 值本来就不存在（ERROR_FILE_NOT_FOUND=2）也算成功
            if rc == 0 || rc == 2 {
                Ok(())
            } else {
                Err(format!("删除启动项失败（错误码 {rc}）"))
            }
        };
        RegCloseKey(hkey);
        result
    }
}

/// 开机自启时校准路径：绿色版文件夹被移动/复制后，注册表里还是旧路径，
/// 自启就会失效甚至指向别人的副本。若当前确实开着自启且路径对不上，静默改回当前 exe。
#[cfg(windows)]
pub fn reconcile_autostart_path() {
    let (enabled, cmd) = autostart_status();
    if !enabled {
        return;
    }
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let exe_lower = exe.to_string_lossy().to_lowercase();
    let matches = cmd
        .as_deref()
        .map(|c| c.to_lowercase().contains(&exe_lower))
        .unwrap_or(false);
    if !matches {
        dbg_log(&format!("[autostart] 路径已变，校准启动项 -> {exe:?}"));
        if let Err(e) = set_autostart(true) {
            dbg_log(&format!("[autostart] 校准失败：{e}"));
        }
    }
}

#[cfg(not(windows))]
pub fn autostart_status() -> (bool, Option<String>) {
    (false, None)
}
#[cfg(not(windows))]
pub fn reconcile_autostart_path() {}
#[cfg(not(windows))]
pub fn set_autostart(_enable: bool) -> Result<(), String> {
    Err("仅支持 Windows".into())
}

/// 命令行里是否带 `--autostart`（开机启动时由 Run 项传入）。
pub fn launched_at_boot() -> bool {
    std::env::args().any(|a| a == "--autostart")
}

/// 一条轻提示（toast）。
pub struct Toast {
    pub text: String,
    pub until: Instant,
}

pub struct State {
    pub settings: Settings,
    pub reminders: Vec<Reminder>,
    pub sessions: Vec<Session>,
    pub pomo: Pomodoro,
    pub queue: VecDeque<Notify>,
    pub current: Option<Notify>,
    /// 稍后提醒队列：(到点时间, 通知)
    pub deferred: Vec<(i64, Notify)>,
    pub toast: Option<Toast>,
    pub dirty: bool,
    pub sn: u64,
    pub sounds: Vec<(String, u32)>,
    /// 托盘模式（窗口被移到屏幕外）
    pub tray_mode: bool,
    /// 打开新建提醒面板
    pub sheet_open: bool,
    /// 正在编辑的提醒索引，None 表示新建
    pub editing: Option<usize>,
    /// 已安排的定时关机 / 重启
    pub power: Option<PowerTask>,
    /// V2.0 任务管理
    pub tasks: Vec<Task>,
}

impl State {
    pub fn from_persist(p: Persist) -> Self {
        let mut me = Self {
            settings: p.settings,
            reminders: p.reminders,
            sessions: p.sessions,
            pomo: p.pomo,
            queue: VecDeque::new(),
            current: None,
            deferred: Vec::new(),
            toast: None,
            dirty: false,
            sn: 0,
            sounds: Vec::new(),
            tray_mode: false,
            sheet_open: false,
            editing: None,
            power: p.power,
            tasks: p.tasks,
        };
        me.pomo.running = false;
        me.pomo.end_ts = None;
        if me.pomo.paused_remaining <= 0 {
            me.pomo.paused_remaining = me.settings.focus_min as i64 * 60;
        }
        me
    }

    pub fn to_persist(&self) -> Persist {
        // 运行中的计时器按「此刻剩余」落盘：重启后停在这个剩余时间上，
        // 而不是回退到上一次手动暂停时的旧值。
        let mut pomo = self.pomo.clone();
        if pomo.running {
            pomo.paused_remaining = pomo.remaining();
            pomo.running = false;
            pomo.end_ts = None;
        }
        Persist {
            schema_version: crate::model::current_schema_version(),
            settings: self.settings.clone(),
            reminders: self.reminders.clone(),
            sessions: self.sessions.clone(),
            power: self.power,
            tasks: self.tasks.clone(),
            pomo,
        }
    }

    pub fn toast(&mut self, text: impl Into<String>) {
        self.toast = Some(Toast {
            text: text.into(),
            until: Instant::now() + Duration::from_millis(2200),
        });
    }

    /// 入队一条强提醒；同一 id 未处理时不重复入队。
    pub fn push_notify(&mut self, n: Notify) {
        let dup = self.queue.iter().any(|q| q.id == n.id)
            || self.current.as_ref().map(|c| c.id == n.id).unwrap_or(false);
        if dup {
            return;
        }
        if self.current.is_none() {
            self.current = Some(n);
        } else {
            self.queue.push_back(n);
        }
    }

    /// 关闭当前通知，并提升队列中的下一条。
    pub fn dismiss_current(&mut self) {
        self.current = None;
        if let Some(n) = self.queue.pop_front() {
            self.current = Some(n);
        }
    }

    /// 稍后提醒当前通知。
    pub fn snooze_current(&mut self) {
        if let Some(mut c) = self.current.take() {
            let due = to_ts(now()) + c.snooze_min.max(1) as i64 * 60;
            c.planned_at = due;
            c.fired_at = due;
            c.sound_played = false;
            self.deferred.push((due, c));
        }
        if let Some(n) = self.queue.pop_front() {
            self.current = Some(n);
        }
    }

    /// 所有待显示的提醒，供堆叠窗口一次性绘制。
    /// 第 0 条是 current，其余按入队顺序——窗口从下往上排，最新的在最上。
    pub fn pending_notices(&self) -> Vec<Notify> {
        let mut v = Vec::with_capacity(1 + self.queue.len());
        if let Some(c) = &self.current {
            v.push(c.clone());
        }
        v.extend(self.queue.iter().cloned());
        v
    }

    /// 按 id 精确关闭一条（堆叠卡片各自独立关闭，关中间的不会串位）。
    pub fn dismiss_by_id(&mut self, id: &str) {
        if self.current.as_ref().map(|c| c.id == id).unwrap_or(false) {
            self.current = None;
            if let Some(n) = self.queue.pop_front() {
                self.current = Some(n);
            }
            return;
        }
        if let Some(i) = self.queue.iter().position(|q| q.id == id) {
            self.queue.remove(i);
        }
    }

    /// 按 id 精确稍后一条。
    pub fn snooze_by_id(&mut self, id: &str) {
        let found = if self.current.as_ref().map(|c| c.id == id).unwrap_or(false) {
            self.current.take()
        } else if let Some(i) = self.queue.iter().position(|q| q.id == id) {
            self.queue.remove(i)
        } else {
            None
        };
        if let Some(mut c) = found {
            let due = to_ts(now()) + c.snooze_min.max(1) as i64 * 60;
            c.planned_at = due;
            c.fired_at = due;
            c.sound_played = false;
            self.deferred.push((due, c));
            if self.current.is_none() {
                if let Some(n) = self.queue.pop_front() {
                    self.current = Some(n);
                }
            }
        }
    }

    /// 窗口级关闭（点系统关闭按钮）：清空全部待显示提醒。
    pub fn dismiss_all(&mut self) {
        self.current = None;
        self.queue.clear();
    }

    /// 自动关闭：从 fired_at（弹出时刻）起算，超过 auto_close_sec 的通知自动消失。
    /// 0 表示需手动关闭，永不自动消失。稍后提醒会重置 fired_at，故会重新计时。
    /// 返回是否关闭了「当前」通知（仅此时才需要停铃声，避免误停其它通知）。
    pub fn auto_dismiss_expired(&mut self, now_ts: i64) -> bool {
        let expired =
            |n: &Notify| n.auto_close_sec > 0 && now_ts >= n.fired_at + n.auto_close_sec as i64;
        // 当前通知可能连续到期（多条都设了自动关闭），逐个关掉并提升下一条。
        let mut closed_current = false;
        loop {
            let hit = self
                .current
                .as_ref()
                .filter(|c| expired(c))
                .map(|c| c.id.clone());
            match hit {
                Some(_) => {
                    self.dismiss_current();
                    closed_current = true;
                }
                None => break,
            }
        }
        // 队列里到期的直接移除，不影响当前正在响的通知。
        let ids: Vec<String> = self
            .queue
            .iter()
            .filter(|n| expired(n))
            .map(|n| n.id.clone())
            .collect();
        for id in ids {
            if let Some(i) = self.queue.iter().position(|q| q.id == id) {
                self.queue.remove(i);
            }
        }
        closed_current
    }

    // ===== V2.0 任务管理（P0）=====

    /// 新建任务，插到列表顶部。返回新任务 id。
    pub fn add_task(
        &mut self,
        title: &str,
        description: &str,
        priority: TaskPriority,
        estimated: u32,
        due_at: Option<i64>,
    ) -> String {
        let mut t = Task::new(title);
        t.description = description.to_string();
        t.priority = priority;
        t.estimated_pomodoros = estimated.max(1);
        t.due_at = due_at;
        let id = t.id.clone();
        self.tasks.insert(0, t);
        self.dirty = true;
        id
    }

    /// 更新任务可编辑字段（P0 不提供编辑入口，供 P1/TODO 复用）。
    pub fn update_task(
        &mut self,
        id: &str,
        title: &str,
        description: &str,
        priority: TaskPriority,
        estimated: u32,
        due_at: Option<i64>,
    ) {
        if let Some(t) = self.tasks.iter_mut().find(|t| t.id == id) {
            t.title = title.to_string();
            t.description = description.to_string();
            t.priority = priority;
            t.estimated_pomodoros = estimated.max(1);
            t.due_at = due_at;
            t.updated_at = crate::model::to_ts(crate::model::now());
            self.dirty = true;
        }
    }

    /// 删除任务。P0 阶段 sessions 尚不含 task_id，无需处理历史归属。
    pub fn delete_task(&mut self, id: &str) -> bool {
        let before = self.tasks.len();
        self.tasks.retain(|t| t.id != id);
        if self.tasks.len() != before {
            self.dirty = true;
            true
        } else {
            false
        }
    }

    /// 切换任务状态（维护完成时间，§5.5）。返回是否找到任务。
    pub fn set_task_status(&mut self, id: &str, status: TaskStatus) -> bool {
        if let Some(t) = self.tasks.iter_mut().find(|t| t.id == id) {
            if t.status != status {
                t.set_status(status);
                self.dirty = true;
            }
            true
        } else {
            false
        }
    }

    pub fn today_focus_count(&self) -> u32 {
        let today = now().date();
        self.sessions
            .iter()
            .filter(|s| from_ts(s.ts).date() == today)
            .count() as u32
    }

    pub fn today_focus_minutes(&self) -> i64 {
        let today = now().date();
        self.sessions
            .iter()
            .filter(|s| from_ts(s.ts).date() == today)
            .map(|s| s.secs / 60)
            .sum()
    }

    /// 最近 7 天的专注轮数（从旧到新）。
    pub fn week_counts(&self) -> Vec<(String, u32, u32)> {
        let n = now().date();
        (0..7)
            .rev()
            .map(|i| {
                let d = n - chrono::Duration::days(i);
                let cnt = self
                    .sessions
                    .iter()
                    .filter(|s| from_ts(s.ts).date() == d)
                    .count() as u32;
                let mins: i64 = self
                    .sessions
                    .iter()
                    .filter(|s| from_ts(s.ts).date() == d)
                    .map(|s| s.secs / 60)
                    .sum();
                (d.format("%m-%d").to_string(), cnt, mins as u32)
            })
            .collect()
    }
}

pub struct Core {
    pub state: Mutex<State>,
    pub ctx: Mutex<Option<egui::Context>>,
    pub quit: AtomicBool,
    pub wanted_page: Mutex<Option<usize>>,
    /// 天气槽位（后台线程写，标题栏读）
    pub weather: Mutex<crate::weather::Slot>,
    /// 手动刷新天气的信号
    pub weather_refresh: AtomicBool,
}

impl Core {
    pub fn new(p: Persist) -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(State::from_persist(p)),
            ctx: Mutex::new(None),
            quit: AtomicBool::new(false),
            wanted_page: Mutex::new(None),
            weather: Mutex::new(crate::weather::Slot::new()),
            weather_refresh: AtomicBool::new(false),
        })
    }

    pub fn attach(&self, ctx: egui::Context) {
        if let Ok(mut g) = self.ctx.lock() {
            *g = Some(ctx);
        }
    }

    pub fn repaint(&self) {
        if let Ok(g) = self.ctx.lock() {
            if let Some(c) = g.as_ref() {
                c.request_repaint();
            }
        }
    }

    pub fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn save_now(&self) {
        let snapshot = { self.lock().to_persist() };
        store::save(&snapshot);
    }
}

/// 启动调度线程：每 200ms 推进时间、检查到点提醒、落盘。
pub fn spawn_engine(core: Arc<Core>) {
    thread::spawn(move || {
        let mut n: u64 = 0;
        let mut last_sn: u64 = 0;
        loop {
            if core.quit.load(Ordering::Relaxed) {
                break;
            }
            tick(&core);
            n += 1;
            let sn = core.lock().current.as_ref().map(|c| c.sn).unwrap_or(0);
            if sn != 0 && sn != last_sn {
                last_sn = sn;
                raise_popup(true);
            } else if sn != 0 && n % 12 == 0 {
                raise_popup(false);
            } else if sn == 0 {
                last_sn = 0;
            }
            thread::sleep(Duration::from_millis(200));
        }
    });
}

fn tick(core: &Arc<Core>) {
    let mut sounds: Vec<(String, u32)> = Vec::new();
    let mut need_save = false;
    let mut repaint = true;
    let mut power_due: Option<PowerKind> = None;
    let mut auto_closed = false;
    {
        let mut guard = core.lock();
        let st = &mut *guard;
        let now_dt = now();
        let now_ts = to_ts(now_dt);

        // 1) 番茄推进
        if let Some((from, to)) = st.pomo.tick(&st.settings) {
            st.dirty = true;
            if from == Phase::Focus {
                let secs = st.settings.focus_min as i64 * 60;
                st.sessions.push(Session {
                    ts: now_ts,
                    secs,
                    title: "专注完成".to_string(),
                });
                if st.sessions.len() > 500 {
                    let cut = st.sessions.len() - 500;
                    st.sessions.drain(0..cut);
                }
            }
            st.sn += 1;
            let title = match from {
                Phase::Focus => "专注结束",
                _ => "休息结束",
            };
            let body = match to {
                Phase::ShortBreak => format!(
                    "这一轮专注完成，去休息 {} 分钟。",
                    st.settings.short_break_min
                ),
                Phase::LongBreak => format!(
                    "完成一个循环，做个长休息吧（{} 分钟）。",
                    st.settings.long_break_min
                ),
                Phase::Focus => "休息结束，开始下一轮专注。".to_string(),
            };
            let n = Notify {
                id: format!("pomo-{}-{}", from.name(), now_ts),
                title: title.to_string(),
                body,
                kind: if from == Phase::Focus {
                    NotifyKind::FocusEnd
                } else {
                    NotifyKind::BreakEnd
                },
                fired_at: now_ts,
                planned_at: now_ts,
                snooze_min: st.settings.default_snooze,
                repeat_sound: st.settings.repeat_times,
                sound: true,
                sound_played: false,
                auto_close_sec: 0,
                sn: st.sn,
            };
            st.push_notify(n);
        }

        // 2) 到点提醒
        let grace = st.settings.grace_min as i64;
        let mut fired: Vec<Notify> = Vec::new();
        for r in st.reminders.iter_mut() {
            if !r.enabled {
                continue;
            }
            let mut guard_n = 0;
            loop {
                let Some(nf) = r.next_fire else { break };
                let nfdt = from_ts(nf);
                if nfdt > now_dt {
                    break;
                }
                let delay_min = (now_dt - nfdt).num_minutes();
                if delay_min <= grace {
                    fired.push(Notify {
                        id: format!("{}@{}", r.id, nf),
                        title: r.title.clone(),
                        body: if r.note.is_empty() {
                            r.schedule_text()
                        } else {
                            r.note.clone()
                        },
                        kind: NotifyKind::Reminder,
                        fired_at: now_ts,
                        planned_at: nf,
                        snooze_min: r.snooze_min,
                        repeat_sound: r.repeat_sound,
                        sound: r.sound,
                        sound_played: false,
                        auto_close_sec: r.auto_close_sec,
                        sn: st.sn,
                    });
                }
                let nxt = r.freq.next_after(r.anchor(), nfdt).map(to_ts);
                r.last_fired = Some(nf);
                r.next_fire = nxt;
                st.dirty = true;
                guard_n += 1;
                if guard_n > 100 {
                    break;
                }
            }
        }
        for n in fired {
            st.sn += 1;
            st.push_notify(n);
        }

        // 3) 稍后提醒到点
        let mut due: Vec<Notify> = Vec::new();
        st.deferred.retain(|(t, n)| {
            if *t <= now_ts {
                due.push(n.clone());
                false
            } else {
                true
            }
        });
        for n in due {
            st.sn += 1;
            let mut n = n;
            n.sn = st.sn;
            st.push_notify(n);
        }

        // 3.5) 自动关闭到点的通知（须手动关闭的不受影响）
        if st.auto_dismiss_expired(now_ts) {
            auto_closed = true;
        }

        // 4) 当前通知是否需要响铃
        let sound_on = st.settings.sound_enabled;
        let custom = st.settings.sound_path.clone();
        let repeat_fallback = st.settings.repeat_times;
        if let Some(c) = st.current.as_mut() {
            if !c.sound_played {
                c.sound_played = true;
                if c.sound && sound_on {
                    let path: PathBuf = if custom.trim().is_empty() {
                        store::builtin_chime()
                    } else {
                        PathBuf::from(custom.trim())
                    };
                    let times = if c.repeat_sound == 0 {
                        repeat_fallback
                    } else {
                        c.repeat_sound
                    };
                    sounds.push((path.to_string_lossy().to_string(), times.max(1)));
                    repaint = true;
                }
            }
        }

        // 4.5) 定时关机 / 重启到点
        if let Some(t) = st.power {
            if now_ts >= t.at {
                st.power = None;
                st.dirty = true;
                power_due = Some(t.kind);
            }
        }

        // 5) toast 过期
        if let Some(t) = &st.toast {
            if Instant::now() > t.until {
                st.toast = None;
            }
        }

        // 6) 落盘（防抖：有变更才写）
        if st.dirty {
            st.dirty = false;
            need_save = true;
        }
    }

    // 自动关闭当前通知：先停掉它残留的铃声，再播下一条新提升通知的铃声。
    if auto_closed {
        stop_sound();
    }
    for (path, times) in sounds {
        play_sound(path, times);
    }
    if need_save {
        core.save_now();
    }
    if repaint {
        core.repaint();
    }
    // 数据先落盘，再交给系统执行；30 秒缓冲内仍可取消
    if let Some(kind) = power_due {
        run_power(kind);
    }
}

/// 播放提示音（后台线程，重复 times 遍）。
pub fn play_sound(path: String, times: u32) {
    thread::spawn(move || {
        for i in 0..times.max(1) {
            if i > 0 {
                thread::sleep(Duration::from_millis(300));
            }
            play_wav(&path);
        }
    });
}

#[cfg(windows)]
fn play_wav(path: &str) {
    use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_FILENAME, SND_NODEFAULT};
    let mut wide: Vec<u16> = path.encode_utf16().collect();
    wide.push(0);
    unsafe {
        PlaySoundW(
            wide.as_ptr(),
            std::ptr::null_mut(),
            SND_FILENAME | SND_NODEFAULT,
        );
    }
}

#[cfg(not(windows))]
fn play_wav(_path: &str) {}

/// 把提醒弹窗重新置顶（防止被其它应用的置顶窗口盖住）。
#[cfg(windows)]
pub fn raise_popup(activate: bool) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        FindWindowW, SetWindowPos, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
        SWP_SHOWWINDOW,
    };
    let mut title: Vec<u16> = "番茄时钟 · 提醒".encode_utf16().collect();
    title.push(0);
    unsafe {
        let h = FindWindowW(std::ptr::null(), title.as_ptr());
        if !h.is_null() {
            let mut flags = SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW;
            if !activate {
                flags |= SWP_NOACTIVATE;
            }
            SetWindowPos(h, HWND_TOPMOST, 0, 0, 0, 0, flags);
            if activate {
                windows_sys::Win32::UI::WindowsAndMessaging::SetForegroundWindow(h);
            }
        }
    }
}

#[cfg(not(windows))]
pub fn raise_popup(_activate: bool) {}

/// 真正执行电源动作。留 30 秒缓冲，期间可用「取消」或 `shutdown /a` 中止。
#[cfg(windows)]
pub fn run_power(kind: PowerKind) {
    let _ = std::process::Command::new("shutdown")
        .args([kind.arg(), "/t", "30", "/c", "番茄时钟：定时任务已到点"])
        .spawn();
}

#[cfg(not(windows))]
pub fn run_power(_kind: PowerKind) {}

/// 中止已经交给系统的关机/重启倒计时。
#[cfg(windows)]
pub fn abort_power() {
    let _ = std::process::Command::new("shutdown").arg("/a").spawn();
}

#[cfg(not(windows))]
pub fn abort_power() {}

/// 主窗口是否被系统最小化。
/// 不走 egui 的 viewport 状态，直接问 Win32：托盘唤起时这一点必须准确，
/// 判断错了就会「确认框画在最小化的窗口里」，用户以为点了没反应。
#[cfg(windows)]
pub fn is_minimized(title: &str) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, IsIconic};
    let mut wide: Vec<u16> = title.encode_utf16().collect();
    wide.push(0);
    unsafe {
        let h = FindWindowW(std::ptr::null(), wide.as_ptr());
        !h.is_null() && IsIconic(h) != 0
    }
}

#[cfg(not(windows))]
pub fn is_minimized(_title: &str) -> bool {
    false
}

/// 按标题找主窗口句柄。
#[cfg(windows)]
fn hwnd_by_title(title: &str) -> *mut std::ffi::c_void {
    use windows_sys::Win32::UI::WindowsAndMessaging::FindWindowW;
    let mut wide: Vec<u16> = title.encode_utf16().collect();
    wide.push(0);
    unsafe { FindWindowW(std::ptr::null(), wide.as_ptr()) }
}

/// 取窗口在屏幕坐标系里的 (left, top, width, height)，仅用于诊断日志。
#[cfg(windows)]
pub fn window_rect(title: &str) -> Option<(i32, i32, i32, i32)> {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect;
    unsafe {
        let h = hwnd_by_title(title);
        if h.is_null() {
            return None;
        }
        let mut r: RECT = std::mem::zeroed();
        if GetWindowRect(h, &mut r) == 0 {
            return None;
        }
        Some((r.left, r.top, r.right - r.left, r.bottom - r.top))
    }
}

#[cfg(not(windows))]
pub fn window_rect(_title: &str) -> Option<(i32, i32, i32, i32)> {
    None
}

/// 把窗口摆到指定位置和尺寸并显示（物理像素）。供托盘监听线程恢复"收起到托盘"的窗口用：
/// 这种状态下窗口被缩到 1×1 丢在屏幕外，`ViewportCommand` 得等 UI 线程跑起来才生效，
/// 而窗口不可见时 UI 线程恰恰可能一直不跑。
#[cfg(windows)]
pub fn place_window(title: &str, x: i32, y: i32, w: i32, h: i32) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SetWindowPos, SWP_NOZORDER, SWP_SHOWWINDOW};
    unsafe {
        let hwnd = hwnd_by_title(title);
        if hwnd.is_null() {
            return false;
        }
        SetWindowPos(
            hwnd,
            std::ptr::null_mut(),
            x,
            y,
            w,
            h,
            SWP_NOZORDER | SWP_SHOWWINDOW,
        ) != 0
    }
}

#[cfg(not(windows))]
pub fn place_window(_title: &str, _x: i32, _y: i32, _w: i32, _h: i32) -> bool {
    false
}

/// 控制窗口是否出现在任务栏。
///
/// 「收起到托盘」只是把窗口缩成 1×1 移到屏幕外，它仍是一个普通顶层窗口，
/// Windows 会在任务栏留一个按钮（用户看到"托盘 + 任务栏两个图标"）。
/// 给窗口加 WS_EX_TOOLWINDOW / 去掉 WS_EX_APPWINDOW 就能把它从任务栏和 Alt+Tab 里摘掉，
/// 同时保留 WS_VISIBLE —— eframe 的 update 必须继续跑，提醒才能照常弹出。
/// SWP_FRAMECHANGED 让系统按新的 exstyle 重新评估任务栏归属。
#[cfg(windows)]
pub fn set_taskbar_visibility(title: &str, visible: bool) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetWindowLongPtrW, SetWindowLongPtrW, SetWindowPos, GWL_EXSTYLE, SWP_FRAMECHANGED,
        SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
    };
    unsafe {
        let h = hwnd_by_title(title);
        if h.is_null() {
            return false;
        }
        let ex = GetWindowLongPtrW(h, GWL_EXSTYLE);
        let wanted = if visible {
            (ex & !(WS_EX_TOOLWINDOW as isize)) | (WS_EX_APPWINDOW as isize)
        } else {
            (ex & !(WS_EX_APPWINDOW as isize)) | (WS_EX_TOOLWINDOW as isize)
        };
        if wanted == ex {
            return true;
        }
        SetWindowLongPtrW(h, GWL_EXSTYLE, wanted);
        SetWindowPos(
            h,
            std::ptr::null_mut(),
            0,
            0,
            0,
            0,
            SWP_FRAMECHANGED | SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
        true
    }
}

#[cfg(not(windows))]
pub fn set_taskbar_visibility(_title: &str, _visible: bool) -> bool {
    false
}

/// 把窗口类的背景画刷设成指定颜色（COLORREF = 0x00BBGGRR）。
///
/// 窗口从 1×1 恢复成正常尺寸时，Windows 会先用「窗口类背景刷」擦一遍客户区，
/// 系统默认刷是白色 —— 这就是托盘唤起主窗口那一瞬间白边/白底闪烁的来源。
/// 把类背景刷改成和 `clear_color` 一致的背景色，首帧渲染前露出的就是主题色，肉眼几乎无感。
#[cfg(windows)]
pub fn set_window_bg(title: &str, r: u8, g: u8, b: u8) -> bool {
    use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};
    use windows_sys::Win32::Graphics::Gdi::{CreateSolidBrush, DeleteObject, InvalidateRect};
    use windows_sys::Win32::UI::WindowsAndMessaging::{SetClassLongPtrW, GCL_HBRBACKGROUND};
    static LAST: AtomicU32 = AtomicU32::new(u32::MAX);
    static BRUSH: AtomicIsize = AtomicIsize::new(0);
    let color = ((b as u32) << 16) | ((g as u32) << 8) | (r as u32);
    if LAST.load(Ordering::Relaxed) == color {
        return true;
    }
    unsafe {
        let h = hwnd_by_title(title);
        if h.is_null() {
            return false;
        }
        let brush = CreateSolidBrush(color);
        if brush.is_null() {
            return false;
        }
        let old = BRUSH.swap(brush as isize, Ordering::Relaxed);
        SetClassLongPtrW(h, GCL_HBRBACKGROUND, brush as isize);
        if old != 0 {
            DeleteObject(old as _);
        }
        InvalidateRect(h, std::ptr::null(), 1);
        LAST.store(color, Ordering::Relaxed);
        true
    }
}

#[cfg(not(windows))]
pub fn set_window_bg(_title: &str, _r: u8, _g: u8, _b: u8) -> bool {
    false
}

/// 把窗口提到最前并抢焦点。
/// 只发一次 `SetForegroundWindow` 会被 Windows 的前台锁挡住（窗口恢复出来了却压在别的窗口后面），
/// 先临时 attach 到前台线程再抢是系统认可的做法，用完立刻 detach。
#[cfg(windows)]
pub fn bring_to_front(title: &str) -> bool {
    use windows_sys::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        BringWindowToTop, GetForegroundWindow, GetWindowThreadProcessId, SetForegroundWindow,
        SetWindowPos, HWND_TOP, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW,
    };
    unsafe {
        let h = hwnd_by_title(title);
        if h.is_null() {
            return false;
        }
        let fg = GetForegroundWindow();
        let fg_tid = if fg.is_null() {
            0
        } else {
            GetWindowThreadProcessId(fg, std::ptr::null_mut())
        };
        let me = GetCurrentThreadId();
        let attached = fg_tid != 0 && fg_tid != me && AttachThreadInput(me, fg_tid, 1) != 0;
        SetWindowPos(
            h,
            HWND_TOP,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
        );
        BringWindowToTop(h);
        SetForegroundWindow(h);
        SetFocus(h);
        if attached {
            AttachThreadInput(me, fg_tid, 0);
        }
        true
    }
}

#[cfg(not(windows))]
pub fn bring_to_front(_title: &str) -> bool {
    false
}

/// 只取消最小化，不抢前台。可以从非 UI 线程调用（`SetFocus` 需要窗口线程，这里不做）。
/// 托盘监听线程用它让窗口先"可见"，UI 线程随后才有机会跑起来做尺寸/置顶处理。
#[cfg(windows)]
pub fn unminimize_only(title: &str) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{IsIconic, ShowWindow, SW_RESTORE};
    unsafe {
        let h = hwnd_by_title(title);
        if h.is_null() {
            return false;
        }
        if IsIconic(h) != 0 {
            ShowWindow(h, SW_RESTORE);
        }
        true
    }
}

#[cfg(not(windows))]
pub fn unminimize_only(_title: &str) -> bool {
    false
}

/// 把被最小化的窗口真正恢复出来并切到前台。
/// 最小化态下 `ViewportCommand::Visible/Focus` 都不会让窗口出现，必须先 `SW_RESTORE`。
/// 只在确实是最小化时才调 `ShowWindow`，避免误把用户最大化的窗口还原成普通尺寸。
#[cfg(windows)]
pub fn unminimize_window(title: &str) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{IsIconic, ShowWindow, SW_RESTORE};
    unsafe {
        let h = hwnd_by_title(title);
        if h.is_null() {
            return false;
        }
        if IsIconic(h) != 0 {
            ShowWindow(h, SW_RESTORE);
        }
        bring_to_front(title)
    }
}

#[cfg(not(windows))]
pub fn unminimize_window(_title: &str) -> bool {
    false
}

/// 让指定标题的窗口走 Win11 的圆角（DWM）。Win10 及更早会静默失败，回落为直角。
#[cfg(windows)]
pub fn round_corners(title: &str) -> bool {
    use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
    /// DWMWA_WINDOW_CORNER_PREFERENCE
    const ATTR: u32 = 33;
    /// DWMWCP_ROUND
    const ROUND: i32 = 2;
    let mut wide: Vec<u16> = title.encode_utf16().collect();
    wide.push(0);
    unsafe {
        let h = windows_sys::Win32::UI::WindowsAndMessaging::FindWindowW(
            std::ptr::null(),
            wide.as_ptr(),
        );
        if !h.is_null() {
            let rc = DwmSetWindowAttribute(
                h,
                ATTR,
                &ROUND as *const i32 as *const std::os::raw::c_void,
                std::mem::size_of::<i32>() as u32,
            );
            return rc >= 0;
        }
    }
    false
}

#[cfg(not(windows))]
pub fn round_corners(_title: &str) -> bool {
    false
}

/// 给无边框窗口设置圆角裁剪区域，半径按物理像素给。
/// DWM 的系统圆角固定 8px，小窗口上几乎看不出来，所以这里再用区域裁剪做一个更大的圆角。
#[cfg(windows)]
pub fn round_window_region(title: &str, radius: i32) -> bool {
    use windows_sys::Win32::Graphics::Gdi::{CreateRoundRectRgn, SetWindowRgn};
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, GetWindowRect};

    #[repr(C)]
    struct Rect {
        left: i32,
        top: i32,
        right: i32,
        bottom: i32,
    }

    let mut wide: Vec<u16> = title.encode_utf16().collect();
    wide.push(0);
    unsafe {
        let hwnd = FindWindowW(std::ptr::null(), wide.as_ptr());
        if hwnd.is_null() {
            return false;
        }
        let mut r = Rect {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        if GetWindowRect(hwnd, &mut r as *mut Rect as *mut _) == 0 {
            return false;
        }
        let w = r.right - r.left;
        let h = r.bottom - r.top;
        if w <= 0 || h <= 0 {
            return false;
        }
        let d = (radius * 2).max(2);
        let rgn = CreateRoundRectRgn(0, 0, w + 1, h + 1, d, d);
        if rgn.is_null() {
            return false;
        }
        // 成功后区域归系统所有，不再 DeleteObject
        SetWindowRgn(hwnd, rgn, 1) != 0
    }
}

#[cfg(not(windows))]
pub fn round_window_region(_title: &str, _radius: i32) -> bool {
    false
}

/// 立即停止正在播放的提示音。
pub fn stop_sound() {
    #[cfg(windows)]
    unsafe {
        windows_sys::Win32::Media::Audio::PlaySoundW(std::ptr::null(), std::ptr::null_mut(), 0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 运行中的计时器落盘时必须按「此刻剩余」冻结，
    /// 否则重启后倒计时会退回到上一次手动暂停的时间点。
    #[test]
    fn persist_freezes_running_timer() {
        let mut st = State::from_persist(Persist::default());
        st.pomo.phase = Phase::Focus;
        st.pomo.running = true;
        st.pomo.end_ts = Some(to_ts(now()) + 600);
        st.pomo.paused_remaining = 1500;

        let out = st.to_persist();
        assert!(!out.pomo.running, "落盘后应是暂停态");
        assert!(out.pomo.end_ts.is_none(), "结束时刻不应落盘");
        assert!(
            (out.pomo.paused_remaining - 600).abs() <= 2,
            "剩余应约为 600 秒，实际 {}",
            out.pomo.paused_remaining
        );
    }

    /// 已暂停的剩余时间要原样保留，不受冻结逻辑影响。
    #[test]
    fn persist_keeps_paused_remaining() {
        let mut st = State::from_persist(Persist::default());
        st.pomo.running = false;
        st.pomo.end_ts = None;
        st.pomo.paused_remaining = 321;
        assert_eq!(st.to_persist().pomo.paused_remaining, 321);
    }

    fn fake_notify(id: &str, auto_close_sec: u32, fired_at: i64) -> Notify {
        Notify {
            id: id.into(),
            title: id.into(),
            body: String::new(),
            kind: NotifyKind::Reminder,
            fired_at,
            planned_at: fired_at,
            snooze_min: 5,
            repeat_sound: 0,
            sound: false,
            sound_played: true,
            auto_close_sec,
            sn: 1,
        }
    }

    #[test]
    fn auto_dismiss_respects_deadline_and_manual_mode() {
        let mut st = State::from_persist(Persist::default());
        let t = 1_000_000i64;
        // 当前：10 秒后自动关；队列：手动关闭（不自动消失）；队尾：5 秒后自动关
        st.push_notify(fake_notify("cur", 10, t));
        st.push_notify(fake_notify("manual", 0, t));
        st.push_notify(fake_notify("q", 5, t));

        // 到第 4 秒：无人到期
        assert!(!st.auto_dismiss_expired(t + 4));
        assert_eq!(st.pending_notices().len(), 3);

        // 到第 6 秒：队尾 q 到期被移除，current 未到期，返回 false（不停铃声）
        assert!(!st.auto_dismiss_expired(t + 6));
        let ids: Vec<_> = st.pending_notices().into_iter().map(|n| n.id).collect();
        assert_eq!(ids, vec!["cur", "manual"]);

        // 到第 11 秒：current 到期，关闭并提升下一条 manual，返回 true
        assert!(st.auto_dismiss_expired(t + 11));
        let ids: Vec<_> = st.pending_notices().into_iter().map(|n| n.id).collect();
        assert_eq!(ids, vec!["manual"]);

        // manual 是手动关闭模式，再久也不消失
        assert!(!st.auto_dismiss_expired(t + 9999));
        assert_eq!(st.pending_notices().len(), 1);
    }

    #[test]
    fn task_crud_and_status_flow() {
        let mut st = State::from_persist(Persist::default());
        let id = st.add_task("写方案", "初稿", TaskPriority::High, 3, None);
        assert_eq!(st.tasks.len(), 1);
        assert_eq!(st.tasks[0].title, "写方案");
        assert_eq!(st.tasks[0].priority, TaskPriority::High);
        assert_eq!(st.tasks[0].estimated_pomodoros, 3);
        assert!(st.dirty);

        st.dirty = false;
        assert!(st.set_task_status(&id, TaskStatus::InProgress));
        assert!(st.tasks[0].completed_at.is_none());
        assert!(st.set_task_status(&id, TaskStatus::Completed));
        assert!(st.tasks[0].completed_at.is_some());
        let done_at = st.tasks[0].completed_at.unwrap();
        assert!(st.set_task_status(&id, TaskStatus::Archived));
        assert_eq!(st.tasks[0].status, TaskStatus::Archived);
        // 离开已完成应清除完成时间（§5.5）
        assert!(st.tasks[0].completed_at.is_none());
        let _ = done_at;

        // 重新打开已完成任务：清完成时间、恢复为进行中
        assert!(st.set_task_status(&id, TaskStatus::Completed));
        assert!(st.tasks[0].completed_at.is_some());
        assert!(st.set_task_status(&id, TaskStatus::InProgress));
        assert!(st.tasks[0].completed_at.is_none());
        assert!(st.dirty);

        // 更新字段
        st.update_task(&id, "写方案 v2", "改", TaskPriority::Low, 5, Some(12345));
        assert_eq!(st.tasks[0].title, "写方案 v2");
        assert_eq!(st.tasks[0].priority, TaskPriority::Low);
        assert_eq!(st.tasks[0].estimated_pomodoros, 5);
        assert_eq!(st.tasks[0].due_at, Some(12345));

        // 删除
        assert!(st.delete_task(&id));
        assert!(st.tasks.is_empty());
        assert!(!st.delete_task(&id));
    }

    #[test]
    fn task_defaults_and_serde_compat() {
        // 默认任务：中优先级 / 1 个番茄 / 待办 / 无完成时间
        let t = Task::default();
        assert_eq!(t.priority, TaskPriority::Medium);
        assert_eq!(t.estimated_pomodoros, 1);
        assert_eq!(t.status, TaskStatus::Pending);
        assert!(t.completed_at.is_none());

        // 老数据（无 schema_version、无 tasks）反序列化：补默认值，不丢失旧字段
        let legacy = r#"{
            "settings": {"focus_min": 30},
            "reminders": [],
            "sessions": [{"ts": 100, "secs": 1800, "title": "专注完成"}],
            "pomo": {"phase": "Focus", "running": false, "end_ts": null,
                     "paused_remaining": 1800, "cycle_done": 1, "total_focus": 1}
        }"#;
        let p: Persist = serde_json::from_str(legacy).unwrap();
        assert_eq!(p.schema_version, 1);
        assert!(p.tasks.is_empty());
        assert_eq!(p.settings.focus_min, 30);
        assert_eq!(p.sessions.len(), 1);
        assert_eq!(p.sessions[0].secs, 1800);
        assert_eq!(p.pomo.total_focus, 1);
    }
}
