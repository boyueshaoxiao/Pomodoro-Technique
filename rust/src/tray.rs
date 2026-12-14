//! 系统托盘：图标 + 右键菜单。
use tray_icon::menu::{Menu, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconAttributes};

pub struct Tray {
    pub _icon: TrayIcon,
    pub show: MenuItem,
    pub toggle: MenuItem,
    pub new: MenuItem,
    pub quit: MenuItem,
    /// 只读的版本行，必须跟着 Tray 一起存活，否则菜单项会被回收
    pub _ver: MenuItem,
}

/// 应用图标（RGBA）：优先用 assets/icon_rgba.bin —— 由 `tools/make_icon.py` 从原始图片生成，
/// 窗口标题栏、任务栏、托盘共用同一张图；资源缺失时退回矢量番茄。
pub fn app_rgba() -> (Vec<u8>, u32, u32) {
    const BLOB: &[u8] = include_bytes!("../assets/icon_rgba.bin");
    if BLOB.len() >= 8 {
        let w = u32::from_le_bytes([BLOB[0], BLOB[1], BLOB[2], BLOB[3]]);
        let h = u32::from_le_bytes([BLOB[4], BLOB[5], BLOB[6], BLOB[7]]);
        let need = w as usize * h as usize * 4;
        if w > 0 && h > 0 && BLOB.len() >= 8 + need {
            return (BLOB[8..8 + need].to_vec(), w, h);
        }
    }
    tomato_rgba()
}

/// 生成一枚 32x32 的番茄图标（RGBA）。
pub fn tomato_rgba() -> (Vec<u8>, u32, u32) {
    const S: u32 = 32;
    let mut buf = vec![0u8; (S * S * 4) as usize];
    let c = 15.5f32;
    for y in 0..S {
        for x in 0..S {
            let dx = x as f32 + 0.5 - c;
            let dy = y as f32 + 0.5 - c;
            let d = (dx * dx + dy * dy).sqrt();
            let i = ((y * S + x) * 4) as usize;
            // 果身
            let mut color = [0u8, 0, 0, 0];
            if d < 12.2 {
                // 顶部略暗，底部略亮，做出体积感
                let t = ((-dy / 12.2) * 0.5 + 0.5).clamp(0.0, 1.0);
                color = [
                    (200.0 + 40.0 * t) as u8,
                    (60.0 + 34.0 * t) as u8,
                    (48.0 + 26.0 * t) as u8,
                    255,
                ];
            }
            // 高光
            if d < 12.2 && dx < -3.0 && dy < -3.0 {
                let h = ((-dx - 3.0) / 9.0 + (-dy - 3.0) / 9.0).clamp(0.0, 1.0);
                let a = (h * 90.0) as u8;
                color[0] = color[0].saturating_add(a / 2);
                color[1] = color[1].saturating_add(a);
                color[2] = color[2].saturating_add(a);
            }
            // 蒂叶
            let leaf = (dy > -14.0 && dy < -9.0 && dx.abs() < 7.5)
                || (dy > -13.5 && dy < -6.5 && dx.abs() < 3.0);
            if leaf {
                color = [56, 148, 96, 255];
            }
            buf[i] = color[0];
            buf[i + 1] = color[1];
            buf[i + 2] = color[2];
            buf[i + 3] = color[3];
        }
    }
    (buf, S, S)
}

pub fn init() -> Option<Tray> {
    let show = MenuItem::new("显示主窗口", true, None);
    let toggle = MenuItem::new("开始专注", true, None);
    let new = MenuItem::new("新建提醒", true, None);
    let quit = MenuItem::new("退出", true, None);
    // 只读项：免安装版最常见的困惑是"我点的到底是不是新版本"，
    // 把构建时间直接摆在菜单里，旧进程还占着托盘时一眼就能看出来。
    let ver = MenuItem::new(
        &format!(
            "版本 {} · 构建 {}",
            env!("CARGO_PKG_VERSION"),
            crate::core::build_stamp()
        ),
        false,
        None,
    );
    let sep1 = PredefinedMenuItem::separator();
    let sep2 = PredefinedMenuItem::separator();
    let sep3 = PredefinedMenuItem::separator();

    let menu = Menu::new();
    menu.append_items(&[&show, &sep1, &toggle, &new, &sep2, &ver, &sep3, &quit])
        .ok()?;

    let (rgba, w, h) = app_rgba();
    let icon = Icon::from_rgba(rgba, w, h).ok()?;

    let attrs = TrayIconAttributes {
        tooltip: Some(format!(
            "番茄时钟 · 构建 {}",
            crate::core::build_stamp()
        )),
        menu: Some(Box::new(menu)),
        icon: Some(icon),
        ..Default::default()
    };
    let tray = match TrayIcon::new(attrs) {
        Ok(t) => t,
        Err(_) => return None,
    };

    Some(Tray {
        _icon: tray,
        show,
        toggle,
        new,
        quit,
        _ver: ver,
    })
}
