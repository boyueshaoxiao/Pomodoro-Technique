#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! 番茄时钟 —— Rust 原生桌面提醒应用（egui / eframe）。
//!
//! - 专注计时（番茄工作法），托盘常驻
//! - 自定义日期 / 时间 / 频率的事件提醒
//! - 到点弹出桌面右下角置顶窗口 + 提示音，必须手动关闭
//! - 数据本地 JSON 持久化，统计与设置即时生效

mod core;
mod lunar;
mod model;
mod store;
mod theme;
mod tray;
mod ui;
mod weather;

use std::sync::Arc;

/// 单实例：命名互斥体（Local\ 前缀＝仅当前登录会话，多用户各自独立）。
/// 免安装版发给别人后，重复双击不会再起第二个托盘图标、两个进程抢写 data.json。
fn single_instance() -> bool {
    if std::env::var("POMODORO_MULTI").is_ok() {
        return true; // 调试用：允许多开
    }
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
    use windows_sys::Win32::System::Threading::CreateMutexW;

    let name: Vec<u16> = std::ffi::OsStr::new("Local\\PomodoroDesktop.SingleInstance")
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        let handle = CreateMutexW(std::ptr::null(), 0, name.as_ptr());
        let err = GetLastError();
        if handle.is_null() {
            return true; // 创建失败不拦着启动
        }
        std::mem::forget(handle); // 句柄随进程退出自动释放
        err != ERROR_ALREADY_EXISTS
    }
}

fn warn_already_running() {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONINFORMATION, MB_OK};
    let text: Vec<u16> = "番茄时钟已经在运行了，但没能自动唤起窗口。\n\n请点击任务栏右下角托盘里的番茄图标，选「显示主窗口」。"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let cap: Vec<u16> = "番茄时钟"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            text.as_ptr(),
            cap.as_ptr(),
            MB_OK | MB_ICONINFORMATION,
        );
    }
}

/// 已有实例时：直接把它的窗口唤起来再退出。
/// 旧版本只弹一个提示框，用户看不到任何变化，很容易误判成"新版没生效"。
fn wake_existing() {
    if core::signal_show_event() {
        return;
    }
    // 事件还没创建（对方刚启动）或跨会话失效，退回 Win32 直接唤起
    if core::is_minimized(ui::MAIN_TITLE) {
        core::unminimize_window(ui::MAIN_TITLE);
    } else if !core::bring_to_front(ui::MAIN_TITLE) {
        warn_already_running();
    }
}

fn window_icon() -> egui::IconData {
    let (rgba, w, h) = tray::app_rgba();
    egui::IconData {
        rgba,
        width: w,
        height: h,
    }
}

fn main() -> eframe::Result<()> {
    if !single_instance() {
        wake_existing();
        return Ok(());
    }
    // 先建好「显示主窗口」事件：后续实例靠它唤起本实例（含收起到托盘的状态）
    core::ensure_show_event();
    // 绿色版文件夹移动后，自启项里的绝对路径会失效——启动时静默校准回当前 exe
    core::reconcile_autostart_path();
    core::dbg_log(&format!(
        "start build={} exe={:?}",
        core::build_stamp(),
        std::env::current_exe().ok()
    ));
    let (data, load_report) = store::load();
    let boot_notice = load_report.message();
    let core: Arc<core::Core> = core::Core::new(data);
    core::spawn_engine(core.clone());
    weather::spawn(core.clone());

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([ui::WIN_W, ui::WIN_H])
            .with_min_inner_size([820.0, 540.0])
            .with_decorations(false)
            .with_resizable(true)
            .with_title("番茄时钟")
            .with_icon(window_icon())
            .with_transparent(false),
        centered: true,
        ..Default::default()
    };

    eframe::run_native(
        "番茄时钟",
        options,
        Box::new(move |cc| {
            theme::load_fonts(&cc.egui_ctx);
            let pal = if core.lock().settings.dark {
                theme::dark()
            } else {
                theme::light()
            };
            theme::apply(&cc.egui_ctx, &pal);
            core.attach(cc.egui_ctx.clone());
            Ok(Box::new(ui::App::new(core.clone(), boot_notice.clone())))
        }),
    )
}
