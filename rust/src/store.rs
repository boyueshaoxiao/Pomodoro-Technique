//! 本地存储：JSON 落盘 + 内置提示音生成。
use std::fs;
use std::io::Write;
use std::path::PathBuf;

use crate::model::{current_schema_version, Persist};

pub fn data_dir() -> PathBuf {
    let base = std::env::var("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("."));
    let dir = base.join("PomodoroDesktop");
    if !dir.exists() {
        let _ = fs::create_dir_all(&dir);
    }
    dir
}

pub fn data_file() -> PathBuf {
    data_dir().join("data.json")
}

/// 加载报告：决定 UI 首帧要给用户什么提示。
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadReport {
    /// 正常载入（文件本就是当前版本）。
    Loaded,
    /// 首次启动，没有数据文件。
    Fresh,
    /// 旧版本数据已备份并按当前版本载入（补默认字段）。
    Migrated { from: u32, to: u32 },
    /// 数据损坏：原文已备份，使用默认数据继续运行。
    CorruptBackup,
    /// 文件版本高于本程序：不降级、不覆盖，只读载入。
    VersionTooNew { found: u32, supported: u32 },
}

impl LoadReport {
    pub fn message(&self) -> Option<String> {
        match self {
            LoadReport::Loaded | LoadReport::Fresh => None,
            LoadReport::Migrated { from, to } => {
                Some(format!("数据已从 v{} 升级到 v{}，原文件已备份", from, to))
            }
            LoadReport::CorruptBackup => {
                Some("数据文件无法解析，已备份原文件并使用空数据启动".into())
            }
            LoadReport::VersionTooNew { found, supported } => Some(format!(
                "数据文件版本 v{} 高于本程序支持的 v{}，已只读载入，请升级程序",
                found, supported
            )),
        }
    }
}

/// 把原始文件备份为 `data.json.bak-<时间戳>`，返回备份路径。
pub fn backup_file(raw: &[u8], suffix: &str) -> Option<PathBuf> {
    let stamp = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
    let path = data_dir().join(format!("data.json.bak-{}-{}", stamp, suffix));
    fs::write(&path, raw).ok().map(|_| path)
}

/// 载入数据；任何失败路径都保留原始文件、不静默清空（§17.1）。
pub fn load() -> (Persist, LoadReport) {
    let p = data_file();
    let raw = match fs::read(&p) {
        Ok(b) => b,
        Err(_) => return (Persist::default(), LoadReport::Fresh),
    };

    // 先看版本（用宽松的 serde_json::Value 读取，缺字段按 v1 处理）。
    let version_field = serde_json::from_slice::<serde_json::Value>(&raw)
        .ok()
        .and_then(|v| v.get("schema_version").and_then(|x| x.as_u64()))
        .map(|x| x as u32);
    let found_version = version_field.unwrap_or(1);
    let current = current_schema_version();

    if found_version > current {
        // 版本超前：绝不降级、绝不覆盖原文件。尽力按当前结构只读解析。
        let data = serde_json::from_slice::<Persist>(&raw).unwrap_or_default();
        return (
            data,
            LoadReport::VersionTooNew {
                found: found_version,
                supported: current,
            },
        );
    }

    match serde_json::from_slice::<Persist>(&raw) {
        Ok(mut data) => {
            // 缺版本号（旧文件）或版本落后都算迁移：先备份原文件，再补默认值并原子写入。
            if version_field.is_none() || found_version < current {
                let _ = backup_file(&raw, "before-migrate");
                data.schema_version = current;
                save(&data);
                (
                    data,
                    LoadReport::Migrated {
                        from: found_version,
                        to: current,
                    },
                )
            } else {
                (data, LoadReport::Loaded)
            }
        }
        Err(_) => {
            let _ = backup_file(&raw, "corrupt");
            (Persist::default(), LoadReport::CorruptBackup)
        }
    }
}

/// 原子写入：先写临时文件再替换，避免崩溃时数据损坏。
pub fn save(data: &Persist) {
    let dir = data_dir();
    if !dir.exists() {
        let _ = fs::create_dir_all(&dir);
    }
    let target = data_file();
    let tmp = dir.join("data.json.tmp");
    if let Ok(text) = serde_json::to_string_pretty(data) {
        if let Ok(mut f) = fs::File::create(&tmp) {
            if f.write_all(text.as_bytes()).is_ok() && f.flush().is_ok() {
                drop(f);
                let _ = fs::rename(&tmp, &target);
            }
        }
    }
}

/// 内置提示音：生成一段双音铃声 WAV，首次使用时写入数据目录。
pub fn builtin_chime() -> PathBuf {
    let p = data_dir().join("chime.wav");
    if !p.exists() {
        let _ = fs::write(&p, make_chime_wav());
    }
    p
}

/// 生成 44.1kHz / 16bit / 单声道 的 WAV 字节。
fn make_chime_wav() -> Vec<u8> {
    const SR: u32 = 44100;
    // (起始秒, 频率, 时长, 振幅)
    let notes: [(f64, f64, f64, f64); 3] = [
        (0.00, 659.25, 0.42, 0.30),
        (0.20, 987.77, 0.55, 0.26),
        (0.42, 1318.51, 0.70, 0.14),
    ];
    let total = 1.35f64;
    let n = (SR as f64 * total) as usize;
    let mut samples = vec![0.0f64; n];
    for (start, freq, dur, amp) in notes {
        let s0 = (start * SR as f64) as usize;
        let len = (dur * SR as f64) as usize;
        for i in 0..len {
            let idx = s0 + i;
            if idx >= n {
                break;
            }
            let t = i as f64 / SR as f64;
            // 快速起音 + 指数衰减
            let attack = (t / 0.012).min(1.0);
            let env = attack * (-3.4 * t / dur).exp();
            let v = (2.0 * std::f64::consts::PI * freq * t).sin()
                + 0.28 * (2.0 * std::f64::consts::PI * (freq * 2.0) * t).sin();
            samples[idx] += v * env * amp;
        }
    }
    let mut out: Vec<u8> = Vec::with_capacity(44 + n * 2);
    let data_len = (n * 2) as u32;
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&SR.to_le_bytes());
    out.extend_from_slice(&(SR * 2).to_le_bytes()); // byte rate
    out.extend_from_slice(&2u16.to_le_bytes()); // block align
    out.extend_from_slice(&16u16.to_le_bytes()); // bits
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        let v = (s.clamp(-1.0, 1.0) * 32000.0) as i16;
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static ENV_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn load_report_messages() {
        assert!(LoadReport::Loaded.message().is_none());
        assert!(LoadReport::Fresh.message().is_none());
        assert!(LoadReport::Migrated { from: 0, to: 1 }
            .message()
            .unwrap()
            .contains("升级"));
        assert!(LoadReport::CorruptBackup
            .message()
            .unwrap()
            .contains("备份"));
        let too_new = LoadReport::VersionTooNew {
            found: 9,
            supported: 1,
        }
        .message()
        .unwrap();
        assert!(too_new.contains("只读"));
    }

    #[test]
    fn save_load_roundtrip_with_schema_and_tasks() {
        let _guard = ENV_LOCK.lock().unwrap();
        // 用独立的临时目录，避免污染真实 APPDATA
        let tmp = std::env::temp_dir().join(format!("pomo-store-test-{}", std::process::id()));
        std::env::set_var("APPDATA", &tmp);
        let mut p = Persist::default();
        assert_eq!(p.schema_version, current_schema_version());
        p.tasks.push(crate::model::Task::new("测试任务"));
        save(&p);
        let (loaded, report) = load();
        assert_eq!(report, LoadReport::Loaded);
        assert_eq!(loaded.schema_version, 1);
        assert_eq!(loaded.tasks.len(), 1);
        assert_eq!(loaded.tasks[0].title, "测试任务");
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn legacy_file_upgrade_preserves_all_old_fields() {
        let _guard = ENV_LOCK.lock().unwrap();
        let tmp = std::env::temp_dir().join(format!("pomo-legacy-test-{}", std::process::id()));
        std::env::set_var("APPDATA", &tmp);
        let _ = fs::create_dir_all(data_dir());
        // 模拟 V0.1 老数据：无 schema_version / 无 tasks / 无 power / 无 auto_close_sec
        let legacy = r#"{
            "settings": {"focus_min": 30, "dark": true, "weather_city": "上海"},
            "reminders": [{"id":"r1","title":"周报","enabled":true,"freq":"Daily",
                "date":"2026-01-01","time":"17:30","next_fire":1800000000}],
            "sessions": [{"ts":1700000000,"secs":1800,"title":"专注完成"}],
            "pomo": {"phase":"Focus","running":false,"end_ts":null,
                "paused_remaining":1800,"cycle_done":2,"total_focus":9}
        }"#;
        fs::write(data_file(), legacy).unwrap();
        let (p, report) = load();
        assert_eq!(report, LoadReport::Migrated { from: 1, to: 1 });
        // 旧字段全部保留
        assert_eq!(p.settings.focus_min, 30);
        assert!(p.settings.dark);
        assert_eq!(p.settings.weather_city, "上海");
        assert_eq!(p.reminders.len(), 1);
        assert_eq!(p.reminders[0].title, "周报");
        assert_eq!(p.reminders[0].freq, crate::model::Freq::Daily);
        assert_eq!(p.sessions.len(), 1);
        assert_eq!(p.sessions[0].secs, 1800);
        assert_eq!(p.pomo.total_focus, 9);
        assert_eq!(p.pomo.cycle_done, 2);
        // 新字段补默认值
        assert!(p.tasks.is_empty());
        assert_eq!(p.schema_version, 1);
        // 迁移后原文件已被新版替换（带 schema_version），且留了备份
        let written = fs::read_to_string(data_file()).unwrap();
        assert!(written.contains("schema_version"));
        let has_backup = fs::read_dir(data_dir())
            .unwrap()
            .filter_map(|e| e.ok())
            .any(|e| e.file_name().to_string_lossy().contains("before-migrate"));
        assert!(has_backup, "迁移前必须备份原文件");
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn corrupt_file_is_backed_up_not_dropped() {
        let _guard = ENV_LOCK.lock().unwrap();
        let tmp = std::env::temp_dir().join(format!("pomo-corrupt-test-{}", std::process::id()));
        std::env::set_var("APPDATA", &tmp);
        let _ = fs::create_dir_all(data_dir());
        fs::write(data_file(), b"{ this is not json }").unwrap();
        let (p, report) = load();
        assert_eq!(report, LoadReport::CorruptBackup);
        assert!(p.tasks.is_empty());
        // 原文件仍在，且生成了 .corrupt 备份
        assert!(data_file().exists());
        let has_backup = fs::read_dir(data_dir())
            .unwrap()
            .filter_map(|e| e.ok())
            .any(|e| {
                e.file_name().to_string_lossy().contains(".bak-")
                    && e.file_name().to_string_lossy().contains("corrupt")
            });
        assert!(has_backup, "损坏数据必须留下备份");
        let _ = fs::remove_dir_all(&tmp);
    }
}
