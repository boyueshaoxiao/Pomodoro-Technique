//! 本地存储：JSON 落盘 + 内置提示音生成。
use std::fs;
use std::io::Write;
use std::path::PathBuf;

use crate::model::Persist;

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

pub fn load() -> Persist {
    let p = data_file();
    if let Ok(s) = fs::read_to_string(&p) {
        if let Ok(d) = serde_json::from_str::<Persist>(&s) {
            return d;
        }
    }
    Persist::default()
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
