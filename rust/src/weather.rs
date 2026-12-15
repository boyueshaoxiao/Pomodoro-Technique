//! 当日天气：Open-Meteo 免费接口（无需 key），后台线程定时拉取。
//!
//! 接口示例：
//! <https://api.open-meteo.com/v1/forecast?latitude=39.9&longitude=116.4&current_weather=true>
//!
//! 位置解析：`forecast` 接口只吃经纬度，不回地名，所以先用 Open-Meteo 的地理编码
//! 接口把「城市名」换成坐标，同时拿到规范地名（省 / 国家），用于界面展示。
//! <https://geocoding-api.open-meteo.com/v1/search?name=北京&count=1&language=zh>
//!
//! 设计要点：
//! - 拉取在独立线程，绝不阻塞 UI 与提醒调度；
//! - 解析出的坐标按城市名缓存，改了城市才会重新解析；
//! - 网络失败不清空旧数据，标题栏继续显示上一次结果，详情里标注错误；
//! - 30 分钟自动刷新一次，也可点击天气卡片里的按钮立即刷新。

use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use serde::Deserialize;

use crate::core::Core;

/// 默认城市与兜底坐标（北京）。
pub const DEFAULT_CITY: &str = "北京";
const DEFAULT_LAT: f64 = 39.9042;
const DEFAULT_LON: f64 = 116.4074;

/// 自动刷新间隔（秒）。
const REFRESH_SECS: u64 = 30 * 60;

/// 天气现象分类，决定绘制哪个矢量图标。
#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Sun,
    SunCloud,
    Cloud,
    Fog,
    Rain,
    Snow,
    Thunder,
}

/// 已解析的位置：城市名 → 坐标 + 展示用的地名。
#[derive(Clone)]
pub struct Coord {
    /// 解析时使用的城市名（作为缓存键）
    pub city: String,
    pub lat: f64,
    pub lon: f64,
    /// 短地名，如「北京」
    pub place: String,
    /// 完整地名，如「北京 · 北京市 · 中国」
    pub full: String,
}

/// 一次拉取得到的当日天气。
#[derive(Clone)]
pub struct Weather {
    pub coord: Coord,
    pub temp: f32,
    pub high: f32,
    pub low: f32,
    pub wind: f32,
    pub desc: &'static str,
    pub kind: Kind,
    /// 是否白天（接口给出的 is_day）
    pub is_day: bool,
    /// 接口返回的当地观测时间（HH:MM）
    pub obs: String,
}

/// 天气槽位：UI 只读它，后台线程写它。
pub struct Slot {
    pub data: Option<Weather>,
    pub error: Option<String>,
    pub loading: bool,
    /// 最近一次成功更新的本地时间（HH:MM）
    pub updated: Option<String>,
    /// 已解析的坐标缓存
    pub coord: Option<Coord>,
}

impl Slot {
    pub fn new() -> Self {
        Self {
            data: None,
            error: None,
            loading: false,
            updated: None,
            coord: None,
        }
    }
}

/// WMO 天气码 → (中文描述, 图标类型)。
pub fn describe(code: u32) -> (&'static str, Kind) {
    match code {
        0 => ("晴", Kind::Sun),
        1 => ("晴间多云", Kind::SunCloud),
        2 => ("多云", Kind::SunCloud),
        3 => ("阴", Kind::Cloud),
        45 | 48 => ("雾", Kind::Fog),
        51 | 53 | 55 => ("毛毛雨", Kind::Rain),
        56 | 57 => ("冻雨", Kind::Rain),
        61 => ("小雨", Kind::Rain),
        63 => ("中雨", Kind::Rain),
        65 => ("大雨", Kind::Rain),
        66 | 67 => ("冻雨", Kind::Rain),
        71 => ("小雪", Kind::Snow),
        73 | 75 => ("大雪", Kind::Snow),
        77 => ("米雪", Kind::Snow),
        80 => ("阵雨", Kind::Rain),
        81 | 82 => ("强阵雨", Kind::Rain),
        85 | 86 => ("阵雪", Kind::Snow),
        95 => ("雷阵雨", Kind::Thunder),
        96 | 99 => ("雷暴冰雹", Kind::Thunder),
        _ => ("未知", Kind::Cloud),
    }
}

// ---------- 接口报文 ----------

#[derive(Deserialize)]
struct Resp {
    current_weather: Option<Current>,
    daily: Option<Daily>,
}

#[derive(Deserialize)]
struct Current {
    temperature: f32,
    windspeed: f32,
    weathercode: u32,
    #[serde(default)]
    is_day: i32,
    #[serde(default)]
    time: String,
}

#[derive(Deserialize)]
struct Daily {
    temperature_2m_max: Vec<f32>,
    temperature_2m_min: Vec<f32>,
}

#[derive(Deserialize)]
struct GeoResp {
    results: Option<Vec<GeoItem>>,
}

#[derive(Deserialize)]
struct GeoItem {
    name: String,
    latitude: f64,
    longitude: f64,
    #[serde(default)]
    admin1: Option<String>,
    #[serde(default)]
    country: Option<String>,
}

/// 最小可用的 URL 百分号编码（城市名含中文，必须转义）。
fn urlencode(s: &str) -> String {
    let mut out = String::new();
    for b in s.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char)
            }
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

/// 环境变量优先：允许直接给经纬度 + 显示名，跳过地理编码。
fn env_coord(city: &str) -> Option<Coord> {
    let lat = std::env::var("POMODORO_WEATHER_LAT")
        .ok()?
        .trim()
        .parse::<f64>()
        .ok()?;
    let lon = std::env::var("POMODORO_WEATHER_LON")
        .ok()?
        .trim()
        .parse::<f64>()
        .ok()?;
    let label = std::env::var("POMODORO_WEATHER_PLACE")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| {
            if city.trim().is_empty() {
                "自定义位置".to_string()
            } else {
                city.trim().to_string()
            }
        });
    Some(Coord {
        city: city.trim().to_string(),
        lat,
        lon,
        place: label.clone(),
        full: format!("{}（自定义坐标 {:.3}, {:.3}）", label, lat, lon),
    })
}

/// 城市名 → 坐标 + 规范地名。
fn resolve(raw: &str) -> Result<Coord, String> {
    let city = raw.trim();
    let q = urlencode(city);
    let url = format!(
        "https://geocoding-api.open-meteo.com/v1/search?name={q}&count=1&language=zh&format=json"
    );
    let body = ureq::get(&url)
        .timeout(Duration::from_secs(8))
        .call()
        .map_err(|e| format!("定位服务不可用：{e}"))?
        .into_string()
        .map_err(|e| format!("读取定位结果失败：{e}"))?;
    let g: GeoResp = serde_json::from_str(&body).map_err(|e| format!("定位结果解析失败：{e}"))?;
    let it = g
        .results
        .and_then(|v| v.into_iter().next())
        .ok_or_else(|| format!("找不到城市「{city}」，换个写法试试（如 北京 / 上海 / 杭州）"))?;

    // 地名去重，避免出现「北京 · 北京市 · 北京市」
    let mut parts: Vec<String> = vec![it.name.clone()];
    if let Some(a) = &it.admin1 {
        if !parts.iter().any(|x| x == a) {
            parts.push(a.clone());
        }
    }
    if let Some(c) = &it.country {
        if !parts.iter().any(|x| x == c) {
            parts.push(c.clone());
        }
    }
    Ok(Coord {
        city: city.to_string(),
        lat: it.latitude,
        lon: it.longitude,
        place: it.name,
        full: parts.join(" · "),
    })
}

fn endpoint(c: &Coord) -> String {
    format!(
        "https://api.open-meteo.com/v1/forecast?latitude={:.4}&longitude={:.4}\
         &current_weather=true&daily=temperature_2m_max,temperature_2m_min\
         &timezone=auto&forecast_days=1",
        c.lat, c.lon
    )
}

fn fetch(coord: Coord) -> Result<Weather, String> {
    let body = ureq::get(&endpoint(&coord))
        .timeout(Duration::from_secs(8))
        .call()
        .map_err(|e| format!("网络请求失败：{e}"))?
        .into_string()
        .map_err(|e| format!("读取响应失败：{e}"))?;

    let r: Resp = serde_json::from_str(&body).map_err(|e| format!("响应解析失败：{e}"))?;
    let c = r
        .current_weather
        .ok_or_else(|| "响应缺少 current_weather".to_string())?;
    let (desc, kind) = describe(c.weathercode);
    let (high, low) = match r.daily {
        Some(d) => (
            d.temperature_2m_max
                .first()
                .copied()
                .unwrap_or(c.temperature),
            d.temperature_2m_min
                .first()
                .copied()
                .unwrap_or(c.temperature),
        ),
        None => (c.temperature, c.temperature),
    };
    // "2026-12-10T13:00" → "13:00"
    let obs = c
        .time
        .split('T')
        .nth(1)
        .map(|s| s.chars().take(5).collect::<String>())
        .unwrap_or_default();
    Ok(Weather {
        coord,
        temp: c.temperature,
        high,
        low,
        wind: c.windspeed,
        desc,
        kind,
        is_day: c.is_day != 0,
        obs,
    })
}

/// 取坐标：env > 缓存 > 地理编码；解析失败且是默认城市时退回默认坐标。
fn coord_for(core: &Arc<Core>, city: &str) -> Result<Coord, String> {
    if let Some(c) = env_coord(city) {
        return Ok(c);
    }
    let cached = {
        let s = core.weather.lock().unwrap_or_else(|e| e.into_inner());
        s.coord.clone()
    };
    if let Some(c) = cached {
        if c.city == city {
            return Ok(c);
        }
    }
    let key = if city.trim().is_empty() {
        DEFAULT_CITY
    } else {
        city
    };
    let res = resolve(key);
    let coord = match res {
        Ok(c) => c,
        Err(e) => {
            // 默认城市解析失败（离线 / 服务异常）时退回内置坐标，至少还能看天气
            if key == DEFAULT_CITY {
                Coord {
                    city: key.to_string(),
                    lat: DEFAULT_LAT,
                    lon: DEFAULT_LON,
                    place: DEFAULT_CITY.to_string(),
                    full: format!("{}（默认坐标）", DEFAULT_CITY),
                }
            } else {
                return Err(e);
            }
        }
    };
    {
        let mut s = core.weather.lock().unwrap_or_else(|e| e.into_inner());
        s.coord = Some(coord.clone());
    }
    Ok(coord)
}

fn refresh_now(core: &Arc<Core>) {
    let city = core.lock().settings.weather_city.clone();
    {
        let mut s = core.weather.lock().unwrap_or_else(|e| e.into_inner());
        s.loading = true;
    }
    core.repaint();

    let res = coord_for(core, &city).and_then(fetch);

    {
        let mut s = core.weather.lock().unwrap_or_else(|e| e.into_inner());
        s.loading = false;
        match res {
            Ok(w) => {
                s.data = Some(w);
                s.error = None;
                s.updated = Some(chrono::Local::now().format("%H:%M").to_string());
            }
            // 失败时保留旧数据，只记录错误，让界面继续显示上次结果
            Err(e) => s.error = Some(e),
        }
    }
    core.repaint();
}

/// 启动天气线程：启动即拉一次，之后每 30 分钟一次；支持手动触发。
pub fn spawn(core: Arc<Core>) {
    thread::spawn(move || loop {
        if core.quit.load(Ordering::Relaxed) {
            return;
        }
        refresh_now(&core);

        // 分段睡眠，保证退出与手动刷新都能及时响应
        for _ in 0..REFRESH_SECS {
            if core.quit.load(Ordering::Relaxed) {
                return;
            }
            if core.weather_refresh.swap(false, Ordering::Relaxed) {
                break;
            }
            thread::sleep(Duration::from_secs(1));
        }
    });
}

/// 请求立即刷新（UI 按钮调用）。
pub fn request_refresh(core: &Arc<Core>) {
    core.weather_refresh.store(true, Ordering::Relaxed);
}
