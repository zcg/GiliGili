use regex::Regex;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashSet},
    sync::LazyLock,
};

macro_rules! captures {
    ($pattern:expr, $text:expr) => {{
        static RE: LazyLock<Option<Regex>> = LazyLock::new(|| Regex::new($pattern).ok());
        RE.as_ref().and_then(|re| re.captures($text))
    }};
}

pub fn distribution(values: impl IntoIterator<Item = f64>) -> Value {
    let mut values: Vec<_> = values.into_iter().filter(|x| x.is_finite()).collect();
    values.sort_by(f64::total_cmp);
    let percentile = |ratio: f64| {
        let idx = values.len().checked_sub(1)? as f64 * ratio;
        let low = values[idx.floor() as usize];
        let high = values[idx.ceil() as usize];
        Some(low + (high - low) * idx.fract())
    };
    json!({"count":values.len(),"median":percentile(0.5),"p95":percentile(0.95),"maximum":values.last()})
}

pub(super) fn version(text: &str) -> (Option<String>, Option<u64>) {
    let name = captures!(
        r"\bversionName=([0-9]+(?:\.[0-9]+){1,3}(?:-(?:dev|preview\.[1-9][0-9]*))?)\s",
        text
    )
    .map(|m| m[1].to_owned());
    let code = captures!(r"\bversionCode=([0-9]+)\b", text).and_then(|m| m[1].parse().ok());
    (name, code)
}

pub(super) fn start(text: &str) -> Value {
    let mut data = json!({"status":"unknown", "launch_state":"unknown","activity_ms":null,"total_ms":null,"wait_ms":null});
    for (key, value) in text.lines().filter_map(|line| line.split_once(':')) {
        let value = value.trim();
        match (key, value) {
            ("Status", "ok" | "timeout") => data["status"] = json!(value),
            ("LaunchState", "COLD" | "WARM" | "HOT") => {
                data["launch_state"] = json!(value.to_ascii_lowercase())
            }
            ("ThisTime", _) => data["activity_ms"] = json!(value.parse::<u64>().ok()),
            ("TotalTime", _) => data["total_ms"] = json!(value.parse::<u64>().ok()),
            ("WaitTime", _) => data["wait_ms"] = json!(value.parse::<u64>().ok()),
            _ => {}
        }
    }
    data
}

pub(super) fn uptime(text: &str) -> Option<u64> {
    let m = captures!(r"^([0-9]{1,12})\.([0-9]{2}) +[0-9]+\.[0-9]{2}$", text.trim())?;
    Some(m[1].parse::<u64>().ok()? * 1000 + m[2].parse::<u64>().ok()? * 10)
}

pub(super) fn home(text: &str, before: Option<u64>, after: Option<u64>, cold: bool) -> Option<Value> {
    let (lo, hi) = (before?, after?);
    if lo > hi {
        return None;
    }
    let mut rows=text.lines().filter_map(|line|{
        let m=captures!(r"^home boot=([0-9]{1,15}) source=(snapshot|stale|load) prior=([0-9]{1,15}) setup=([0-9]{1,8}) ready=([0-9]{1,8}) submitted=([0-9]{1,8})$",line)?;
        let field=|i:usize|m[i].parse::<u64>().ok();
        let (boot,prior,setup,ready,submitted)=(field(1)?,field(3)?,field(4)?,field(5)?,field(6)?);
        (boot>=lo && boot<hi+10 && setup<=ready && ready<=submitted).then(||json!({
            "source":&m[2],"activity_setup_ms":setup,"viewable_ms":ready,"submitted_ms":submitted,
            "since_process_ms":cold.then_some(prior+submitted)
        }))
    });
    let row = rows.next()?;
    rows.next().is_none().then_some(row)
}

pub fn parse_proc(text: &str) -> Option<(u64, u64)> {
    let mut fields = text.rsplit_once(')')?.1.split_whitespace();
    let user = fields.nth(11)?.parse::<u64>().ok()?;
    let system = fields.next()?.parse().ok()?;
    Some((user.checked_add(system)?, fields.nth(6)?.parse().ok()?))
}

fn cpu_percent(field: &str) -> Option<f64> {
    field
        .trim_end_matches('%')
        .replace(',', "")
        .parse::<f64>()
        .ok()
        .filter(|v| (0.0..=25600.0).contains(v))
}

pub(super) fn top(text: &str, pid: u32) -> Option<f64> {
    let mut indexes = None;
    for line in text.lines() {
        let row: Vec<_> = line.split_whitespace().collect();
        if let Some(id) = row.iter().position(|s| *s == "PID") {
            indexes = row
                .iter()
                .position(|s| matches!(*s, "%CPU" | "CPU%"))
                .map(|cpu| (id, cpu));
        } else if let Some((id, cpu)) = indexes
            && row.get(id).and_then(|s| s.parse::<u32>().ok()) == Some(pid)
        {
            return cpu_percent(row.get(cpu)?);
        }
    }
    None
}

pub(super) fn cpuinfo(text: &str, pid: u32) -> Option<f64> {
    text.lines().find_map(|line| {
        let m = captures!(r"^\s*([0-9.]+)%\s+([0-9]+)/[^:]+:", line)?;
        if m[2].parse::<u32>().ok()? == pid {
            cpu_percent(&m[1])
        } else {
            None
        }
    })
}

pub fn parse_memory(text: &str) -> Value {
    const FIELDS: [(&str, &str); 10] = [
        ("TOTAL PSS", "pss_kib"),
        ("TOTAL RSS", "rss_kib"),
        ("TOTAL SWAP PSS", "swap_pss_kib"),
        ("Native Heap", "native_heap_pss_kib"),
        ("Java Heap", "java_heap_pss_kib"),
        ("Graphics", "graphics_pss_kib"),
        ("Views", "views"),
        ("Activities", "activities"),
        ("AppContexts", "app_contexts"),
        ("ViewRootImpl", "view_roots"),
    ];
    let mut result = json!({});
    for (label, key) in FIELDS {
        let value = text.match_indices(label).find_map(|(index, _)| {
            if text[..index].ends_with(|c: char| c.is_alphanumeric() || c == '_') {
                return None;
            }
            let rest = text[index + label.len()..]
                .strip_prefix(':')?
                .trim_start_matches([' ', '\t']);
            let number = rest.split(|c: char| !c.is_ascii_digit() && c != ',').next()?;
            if number.starts_with(',') || number.len() > 20 {
                return None;
            }
            number.replace(',', "").parse::<u64>().ok()
        });
        result[key] = json!(value);
    }
    if result["pss_kib"].is_null()
        && let Some(m) = captures!(r"(?m)^\s*TOTAL\s+([0-9]+)(?:\s+[0-9]+){3}", text)
    {
        result["pss_kib"] = json!(m[1].parse::<u64>().ok());
    }
    result
}

pub fn parse_bitmap_memory(text: &str) -> Value {
    let entry = |label: &str| -> Option<(u64, u64)> {
        text.lines().find_map(|line| {
            let trimmed = line.trim();
            let rest = trimmed.strip_prefix(label)?.strip_prefix(':')?.trim();
            let mut parts = rest.split_ascii_whitespace();
            let count = parts.next()?.replace(',', "").parse::<u64>().ok()?;
            let kib = parts.next()?.replace(',', "").parse::<u64>().ok()?;
            Some((count, kib))
        })
    };
    let malloced = entry("Bitmap (malloced)");
    let nonmalloced = entry("Bitmap (nonmalloced)");
    let total_kib = match (malloced, nonmalloced) {
        (Some((_, a)), Some((_, b))) => Some(a + b),
        (Some((_, a)), None) | (None, Some((_, a))) => Some(a),
        (None, None) => None,
    };
    let total_count = match (malloced, nonmalloced) {
        (Some((a, _)), Some((b, _))) => Some(a + b),
        (Some((a, _)), None) | (None, Some((a, _))) => Some(a),
        (None, None) => None,
    };
    json!({
        "malloced_count": malloced.map(|(c, _)| c),
        "malloced_kib": malloced.map(|(_, k)| k),
        "nonmalloced_count": nonmalloced.map(|(c, _)| c),
        "nonmalloced_kib": nonmalloced.map(|(_, k)| k),
        "total_count": total_count,
        "total_kib": total_kib,
    })
}

fn parse_byte_size(amount: f64, unit: &str) -> Option<u64> {
    if !amount.is_finite() || amount < 0.0 {
        return None;
    }
    let scale = match unit {
        "B" | "bytes" | "byte" => 1.0,
        "KB" | "KiB" => 1024.0,
        "MB" | "MiB" => 1024.0 * 1024.0,
        "GB" | "GiB" => 1024.0 * 1024.0 * 1024.0,
        _ => return None,
    };
    Some((amount * scale).round() as u64)
}

pub fn parse_gpu_image_bytes(text: &str) -> Option<u64> {
    let mut in_gpu = false;
    let mut in_image = false;
    let mut total: u64 = 0;
    let mut found = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed == "GPU Caches:" {
            in_gpu = true;
            in_image = false;
            continue;
        }
        if !in_gpu {
            continue;
        }
        if trimmed.starts_with("Total GPU memory usage:") || trimmed.starts_with("Profile data") {
            break;
        }
        let indent = line.len() - line.trim_start_matches(' ').len();
        if indent <= 2 && trimmed.ends_with(':') {
            in_image = trimmed == "Image:";
            continue;
        }
        if in_image
            && let Some((_, rest)) = trimmed.split_once(':')
            && let Some(m) =
                captures!(r"^\s*([0-9]+(?:\.[0-9]+)?)\s+(bytes|byte|B|KiB|KB|MiB|MB|GiB|GB)\b", rest)
            && let Ok(amount) = m[1].parse::<f64>()
            && let Some(bytes) = parse_byte_size(amount, &m[2])
        {
            total = total.saturating_add(bytes);
            found = true;
        }
    }
    found.then_some(total)
}

pub fn parse_display_size(text: &str) -> Option<(u32, u32)> {
    let extract = |prefix: &str| {
        text.lines().find_map(|line| {
            let rest = line.trim().strip_prefix(prefix)?.trim();
            let (w, h) = rest.split_once('x')?;
            let w = w.trim().parse::<u32>().ok()?;
            let h = h.trim().parse::<u32>().ok()?;
            (w > 0 && h > 0 && w <= 16384 && h <= 16384).then_some((w, h))
        })
    };
    extract("Override size:").or_else(|| extract("Physical size:"))
}

pub fn parse_thermal(text: &str) -> Value {
    let status =
        captures!(r"(?i)Thermal Status\s*[:=]\s*([0-6])\b", text).and_then(|m| m[1].parse::<u8>().ok());
    let mut max = BTreeMap::new();
    for row in text.split("Temperature{").skip(1) {
        if let Some(m) = captures!(r"^mValue=([-0-9.]+),\s*mType=([0-3]),[^}]*\}", row)
            && let Ok(value) = m[1].parse::<f64>()
            && (-40.0..=200.0).contains(&value)
        {
            let class = match &m[2] {
                "0" => "cpu",
                "1" => "gpu",
                "2" => "battery",
                _ => "skin",
            };
            max.entry(class)
                .and_modify(|v: &mut f64| *v = v.max(value))
                .or_insert(value);
        }
    }
    json!({"status":status,"temperature_c_max":max})
}

pub fn parse_refresh(sf: &str, display: &str) -> Value {
    if let Some(ns) = sf
        .trim()
        .lines()
        .next()
        .and_then(|line| line.trim().parse::<u64>().ok())
        && (1_000_000..=100_000_000).contains(&ns)
    {
        return json!({"hz":1e9/ns as f64,"source":"surfaceflinger_period"});
    }
    for (m, source) in [
        (
            captures!(r"mActive(?:Sf)?DisplayMode[^\n]*refreshRate[=:]\s*([0-9.]+)", display),
            "display_active_mode",
        ),
        (
            captures!(r"mActiveMode[^\n]*refreshRate[=:]\s*([0-9.]+)", display),
            "display_active_mode",
        ),
        (captures!(r"renderFrameRate[=: ]+([0-9.]+)", display), "display_render_rate"),
    ] {
        if let Some(rate) = m.and_then(|m| m[1].parse::<f64>().ok())
            && (10.0..=1000.0).contains(&rate)
        {
            return json!({"hz":rate,"source":source});
        }
    }
    json!({"hz":null,"source":"unavailable"})
}

pub(super) fn state(power: &str, activity: &str, exists: bool) -> Value {
    let screen = captures!(r"Display Power:\s*state=(ON|OFF|DOZE|DOZE_SUSPEND|VR)\b", power)
        .map(|m| m[1].to_ascii_lowercase())
        .or_else(|| {
            captures!(r"mWakefulness=(Awake|Asleep|Dozing|Dreaming)\b", power).map(|m| {
                match &m[1] {
                    "Awake" => "on",
                    "Asleep" => "off",
                    "Dozing" => "doze",
                    _ => "dreaming",
                }
                .to_owned()
            })
        });
    let mut app = if exists { "unknown" } else { "absent" };
    if exists {
        for line in activity.lines() {
            if captures!(r"(?:mResumedActivity|topResumedActivity)\s*[:=]", line).is_some() {
                if captures!(r"\bio\.github\.giligili/", line).is_some() {
                    app = "foreground";
                    break;
                }
                app = "background";
            }
        }
    }
    json!({"screen":screen,"app":app})
}

pub fn parse_log_line(line: &str) -> Option<(f64, Value)> {
    let m = captures!(
        r"^\s*([0-9]+\.[0-9]+)\s+[0-9]+\s+[0-9]+\s+[VDIWEF]\s+(nsh|GiliGiliMedia)\s*:\s*(.*)$",
        line
    )?;
    let time = m[1].parse::<f64>().ok().filter(|t| t.is_finite())?;
    let mut message = m.get(3)?.as_str();
    if &m[2] == "nsh" {
        message = captures!(r"^ui_nsh(?:::[A-Za-z_][A-Za-z_0-9]*)*:\s+(.*)$", message)?
            .get(1)?
            .as_str();
    } else if let Some(m) = captures!(
        concat!(
            r"^release (?:mpv droppedFrames=([0-9]+)",
            r"|exo renderedFrames=([0-9]+) audioBuffers=([0-9]+) droppedFrames=([0-9]+)",
            r"|renderedFrames=([0-9]+) droppedFrames=([0-9]+) audioBuffers=([0-9]+))",
            r" firstFrameMs=(-?[0-9]+) retries=([0-9]+) videoDecoder=[A-Za-z0-9_.-]* audioDecoder=[A-Za-z0-9_.-]*$"
        ),
        message
    ) {
        let number = |i| m.get(i)?.as_str().parse::<u64>().ok();
        return Some((
            time,
            json!({"kind":"release","counter_scope":"source_cumulative",
                "engine":if m.get(1).is_some(){"mpv"}else{"exo"},
                "dropped_frames":number(1).or_else(||number(4)).or_else(||number(6))?,
                "rendered_frames":number(2).or_else(||number(5)),
                "audio_buffers":number(3).or_else(||number(7)),
                "first_frame_ms":number(8),"retries":number(9)?
            }),
        ));
    } else if let Some(m) = captures!(
        r"^error category=(invalid_source|initialization|http|io|format|decoder|audio_output|drm|playback|memory_pressure)(?: code=([0-9]+) retry=(true|false))?(?: at=[A-Za-z0-9_.]+)?$",
        message
    ) {
        return Some((
            time,
            json!({"kind":"error","category":&m[1],
                "code":m.get(2).and_then(|v|v.as_str().parse::<u64>().ok()),
                "retry":m.get(3).map(|v|v.as_str()=="true")
            }),
        ));
    }
    let event = if let Some(m) = captures!(
        r"^first frame id=[0-9]+ ms=(-?[0-9]+) size=([0-9]+)x([0-9]+) decoder=[A-Za-z0-9_.-]* candidate=([0-9]+)$",
        message
    ) {
        json!({"kind":"first_frame","latency_ms":m[1].parse::<i64>().ok()?.max(0),"width":m[2].parse::<u32>().ok()?,"height":m[3].parse::<u32>().ok()?,"candidate":m[4].parse::<u32>().ok()?})
    } else {
        let m = captures!(
            r"^media id=[0-9]+ (loading|ready|buffering|ended|error) playing=(true|false) position=-?[0-9]+ duration=-?[0-9]+ dropped=([0-9]+) released=(true|false)$",
            message
        )?;
        json!({"kind":"media_state","phase":&m[1],"playing":&m[2]=="true",
            "dropped_frames":m[3].parse::<u64>().ok()?,"released":&m[4]=="true"})
    };
    Some((time, event))
}

#[derive(Default)]
pub struct Logs {
    cursor: f64,
    seen: HashSet<String>,
    started: Option<f64>,
    pub(super) state: Value,
}

impl Logs {
    pub(super) fn advance(&mut self, text: &str) {
        self.consume(text, true);
        self.state = Value::Null;
    }

    pub fn consume(&mut self, text: &str, baseline: bool) -> Vec<Value> {
        let mut events = Vec::new();
        for (time, mut event) in text.lines().filter_map(parse_log_line) {
            if time < self.cursor {
                continue;
            }
            if time > self.cursor {
                self.cursor = time;
                self.seen.clear();
            }
            if !self.seen.insert(event.to_string()) {
                continue;
            }
            let start = *self.started.get_or_insert(time);
            if event["kind"] == "media_state" {
                self.state = json!({"phase":event["phase"],"playing":event["playing"],"released":event["released"]});
            }
            if !baseline {
                event["relative_log_s"] = json!(((time - start) * 1e6).round() / 1e6);
                events.push(event);
            }
        }
        events
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProcTicks {
    pub pid: u32,
    pub ticks: u64,
    pub start_ticks: u64,
}

#[derive(Clone, Debug, Default)]
pub struct TreeSnapshot {
    pub uptime_s: Option<f64>,
    pub screen_on: bool,
    pub focused_package: Option<String>,
    pub procs: Vec<ProcTicks>,
    pub total_pss_kib: Option<u64>,
    pub process_count: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodecMetric {
    pub seq: u64,
    pub codec: String,
    pub mime: String,
    pub width: u32,
    pub height: u32,
    pub playback_duration_s: u64,
    pub input_frames: u64,
}

impl CodecMetric {
    pub fn codec_family(&self) -> &'static str {
        let mime = self.mime.to_ascii_lowercase();
        let name = self.codec.to_ascii_lowercase();
        if mime == "video/avc" || name.contains("avc") || name.contains("h264") {
            "H.264（AVC）"
        } else if mime == "video/hevc" || name.contains("hevc") || name.contains("h265") {
            "H.265（HEVC）"
        } else if mime == "video/av01" || name.contains("av1") || name.contains("av01") {
            "AV1"
        } else if mime == "video/x-vnd.on2.vp9" || name.contains("vp9") {
            "VP9"
        } else {
            "其他"
        }
    }

    pub fn matches_codec(&self, expected: &str) -> bool {
        match expected.to_ascii_lowercase().as_str() {
            "avc" | "h264" | "h.264" => self.codec_family() == "H.264（AVC）",
            "hevc" | "h265" | "h.265" => self.codec_family() == "H.265（HEVC）",
            "av1" | "av01" => self.codec_family() == "AV1",
            "vp9" => self.codec_family() == "VP9",
            _ => false,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DeviceHardware {
    pub brand: Option<String>,
    pub model: Option<String>,
    pub soc: Option<String>,
    pub android_release: Option<String>,
    pub sdk: Option<u32>,
    pub memory_gb: Option<u64>,
}

impl DeviceHardware {
    pub fn format_environment(&self, display: Option<(u32, u32)>, refresh_hz: Option<f64>) -> String {
        let mut parts = Vec::new();
        let name = match (self.brand.as_deref(), self.model.as_deref()) {
            (Some(brand), Some(model))
                if !model.to_ascii_lowercase().starts_with(&brand.to_ascii_lowercase()) =>
            {
                format!("{brand} {model}")
            }
            (_, Some(model)) => model.to_owned(),
            (Some(brand), None) => brand.to_owned(),
            (None, None) => "Android".to_owned(),
        };
        if let Some(soc) = self.soc.as_deref().filter(|s| !s.is_empty()) {
            parts.push(format!("{name} ({soc})"));
        } else {
            parts.push(name);
        }
        if let Some(gb) = self.memory_gb {
            parts.push(format!("{gb} GB"));
        }
        if let Some(rel) = self.android_release.as_deref().filter(|s| !s.is_empty()) {
            parts.push(format!("Android {rel}"));
        } else if let Some(sdk) = self.sdk {
            parts.push(format!("Android API {sdk}"));
        }
        if let Some((w, h)) = display {
            parts.push(format!("{w}×{h}"));
        }
        if let Some(hz) = refresh_hz {
            parts.push(format!("{} Hz", hz.round() as u32));
        }
        parts.join(" · ")
    }
}

pub fn parse_any_version(text: &str) -> Option<String> {
    captures!(r"\bversionName=([^\s]+)", text).map(|m| m[1].to_owned())
}

pub fn parse_app_uid(text: &str) -> Option<u32> {
    captures!(r"\b(?:appId|userId)=([0-9]+)\b", text).and_then(|m| m[1].parse().ok())
}

pub fn parse_resolved_component(text: &str) -> Option<String> {
    text.lines().rev().find_map(|line| {
        let trimmed = line.trim();
        let (pkg, cls) = trimmed.split_once('/')?;
        if !pkg.is_empty()
            && !cls.is_empty()
            && !trimmed.contains(char::is_whitespace)
            && pkg
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_'))
            && cls
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'$'))
        {
            Some(trimmed.to_owned())
        } else {
            None
        }
    })
}

pub fn parse_package_pids(ps_output: &str, package: &str) -> Vec<(u32, String)> {
    let prefix = format!("{package}:");
    let mut out = Vec::new();
    for line in ps_output.lines() {
        let mut fields = line.split_whitespace();
        let Some(pid) = fields.next().and_then(|s| s.parse::<u32>().ok()) else {
            continue;
        };
        let Some(name) = fields.next() else {
            continue;
        };
        if name == package || name.starts_with(&prefix) {
            out.push((pid, name.to_owned()));
        }
    }
    out
}

pub fn parse_focused_package(raw: &str) -> Option<String> {
    raw.lines().find_map(|line| {
        let inner = line.trim().strip_prefix("mCurrentFocus=Window{")?.strip_suffix('}')?;
        let (_, component) = inner.rsplit_once(char::is_whitespace)?;
        let (pkg, _) = component.split_once('/')?;
        (!pkg.is_empty()).then(|| pkg.to_owned())
    })
}

pub fn parse_tree_snapshot(raw: &str) -> TreeSnapshot {
    let mut snapshot = TreeSnapshot::default();
    let mut section = "";
    let mut current_pid: Option<u32> = None;
    let mut mem_buf = String::new();
    let mut pss_total: u64 = 0;
    let mut pss_count: usize = 0;

    let flush_mem = |buf: &mut String, total: &mut u64, count: &mut usize| {
        if !buf.is_empty() {
            if let Some(pss) = parse_memory(buf)["pss_kib"].as_u64() {
                *total = total.saturating_add(pss);
                *count += 1;
            }
            buf.clear();
        }
    };

    for line in raw.lines() {
        if let Some(rest) = line.strip_prefix("__") {
            flush_mem(&mut mem_buf, &mut pss_total, &mut pss_count);
            if rest == "UPTIME__" {
                section = "uptime";
                current_pid = None;
            } else if rest == "POWER__" {
                section = "power";
                current_pid = None;
            } else if rest == "FOCUS__" {
                section = "focus";
                current_pid = None;
            } else if let Some(pid_str) = rest.strip_prefix("PROC__ ") {
                section = "proc";
                current_pid = pid_str.trim().parse().ok();
            } else if let Some(pid_str) = rest.strip_prefix("MEM__ ") {
                section = "mem";
                current_pid = pid_str.trim().parse().ok();
            }
            continue;
        }
        match section {
            "uptime" => {
                if snapshot.uptime_s.is_none() {
                    snapshot.uptime_s = line
                        .split_whitespace()
                        .next()
                        .and_then(|s| s.parse::<f64>().ok())
                        .filter(|v| v.is_finite() && *v > 0.0);
                }
            }
            "power" => {
                let s = state(line, "", true);
                if s["screen"] == "on" {
                    snapshot.screen_on = true;
                }
            }
            "focus" => {
                if snapshot.focused_package.is_none() {
                    snapshot.focused_package = parse_focused_package(line);
                }
            }
            "proc" => {
                if let Some(pid) = current_pid
                    && let Some((ticks, start_ticks)) = parse_proc(line)
                {
                    snapshot.procs.push(ProcTicks { pid, ticks, start_ticks });
                }
            }
            "mem" if current_pid.is_some() => {
                mem_buf.push_str(line);
                mem_buf.push('\n');
            }
            _ => {}
        }
    }
    flush_mem(&mut mem_buf, &mut pss_total, &mut pss_count);
    snapshot.process_count = snapshot.procs.len();
    if pss_count > 0 {
        snapshot.total_pss_kib = Some(pss_total);
    }
    snapshot
}

pub fn parse_codec_metrics(raw: &str, uid: u32) -> Vec<CodecMetric> {
    let mut results = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        let Some((seq_str, rest)) = trimmed.split_once(": {codec, ") else {
            continue;
        };
        let Ok(seq) = seq_str.trim().parse::<u64>() else {
            continue;
        };
        let uid_marker = format!("({uid}, ");
        if !rest.contains(&uid_marker) {
            continue;
        }
        let field = |key: &str| -> Option<&str> {
            let pat = format!("android.media.mediacodec.{key}=");
            let after = rest.split_once(&pat)?.1;
            let end = after.find([',', ')']).unwrap_or(after.len());
            Some(after[..end].trim())
        };
        if field("mode") != Some("video") || field("encoder") != Some("0") {
            continue;
        }
        let Some(codec) = field("codec").filter(|s| !s.is_empty()) else {
            continue;
        };
        let Some(mime) = field("mime").filter(|s| !s.is_empty()) else {
            continue;
        };
        let Some(width) = field("width").and_then(|s| s.parse::<u32>().ok()) else {
            continue;
        };
        let Some(height) = field("height").and_then(|s| s.parse::<u32>().ok()) else {
            continue;
        };
        let playback_duration_s = field("playback-duration-sec")
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        let input_frames = field("video.input.frames")
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);
        results.push(CodecMetric {
            seq,
            codec: codec.to_owned(),
            mime: mime.to_owned(),
            width,
            height,
            playback_duration_s,
            input_frames,
        });
    }
    results
}

pub fn parse_media_session_playing(raw: &str, package: &str) -> bool {
    let target = format!("package={package}");
    let mut matching = false;
    for line in raw.lines() {
        let trimmed = line.trim();
        if let Some(pkg_part) = trimmed.strip_prefix("package=") {
            matching = pkg_part.split_whitespace().next() == Some(package);
            continue;
        }
        if trimmed.contains(&target) {
            matching = true;
            continue;
        }
        if matching && trimmed.contains("state=PLAYING(") {
            return true;
        }
    }
    false
}

pub fn parse_audio_playing(raw: &str, uid: u32) -> bool {
    let marker = format!("u/pid:{uid}/");
    raw.lines().any(|line| {
        line.contains("AudioPlaybackConfiguration")
            && line.contains(&marker)
            && line.contains("state:started")
    })
}

pub fn parse_device_hardware(raw: &str) -> DeviceHardware {
    let mut hw = DeviceHardware::default();
    for line in raw.lines() {
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let v = v.trim();
        if v.is_empty() {
            continue;
        }
        match k.trim() {
            "brand" => hw.brand = Some(v.to_owned()),
            "model" => hw.model = Some(v.to_owned()),
            "soc" => hw.soc = Some(v.to_owned()),
            "release" => hw.android_release = Some(v.to_owned()),
            "sdk" => hw.sdk = v.parse().ok(),
            "mem_kib" => {
                if let Ok(kib) = v.parse::<u64>() {
                    let gib = kib as f64 / (1024.0 * 1024.0);
                    let tiers = [2_u64, 3, 4, 6, 8, 12, 16, 24, 32];
                    let gb = tiers
                        .into_iter()
                        .find(|&tier| gib <= tier as f64 && gib >= tier as f64 * 0.80)
                        .unwrap_or_else(|| gib.round() as u64);
                    if gb > 0 {
                        hw.memory_gb = Some(gb);
                    }
                }
            }
            _ => {}
        }
    }
    hw
}

#[cfg(test)]
mod showcase_parse_tests {
    use super::*;

    #[test]
    fn parses_multi_process_tree_snapshot_and_sums_pss() {
        let mut proc_fields = ["0"; 24];
        proc_fields[0] = "S";
        proc_fields[11] = "100";
        proc_fields[12] = "50";
        proc_fields[19] = "50000";
        let stat_a = format!("24431 (tv.danmaku.bili) {}", proc_fields.join(" "));
        proc_fields[11] = "40";
        proc_fields[12] = "10";
        proc_fields[19] = "50010";
        let stat_b = format!("30167 (tv.danmaku.bili:web) {}", proc_fields.join(" "));

        let raw = format!(
            "__UPTIME__\n1234.56 4321.00\n\
             __POWER__\n  mWakefulness=Awake\n\
             __FOCUS__\n  mCurrentFocus=Window{{123 u0 tv.danmaku.bili/.MainActivityV2}}\n\
             __PROC__ 24431\n{stat_a}\n\
             __MEM__ 24431\n           TOTAL PSS:   570357            TOTAL RSS:   584672\n\
             __PROC__ 30167\n{stat_b}\n\
             __MEM__ 30167\n           TOTAL PSS:   226587            TOTAL RSS:   418144\n"
        );
        let snap = parse_tree_snapshot(&raw);
        assert_eq!(snap.uptime_s, Some(1234.56));
        assert!(snap.screen_on);
        assert_eq!(snap.focused_package.as_deref(), Some("tv.danmaku.bili"));
        assert_eq!(snap.process_count, 2);
        assert_eq!(snap.procs[0], ProcTicks { pid: 24431, ticks: 150, start_ticks: 50000 });
        assert_eq!(snap.procs[1], ProcTicks { pid: 30167, ticks: 50, start_ticks: 50010 });
        assert_eq!(snap.total_pss_kib, Some(570_357 + 226_587));
    }

    #[test]
    fn parses_package_pids_without_matching_sibling_packages() {
        let ps = "\
10265  9920 tv.danmaku.bili:download\n\
 9920 tv.danmaku.bili:download\n\
24431 tv.danmaku.bili\n\
22623 tv.danmaku.bilibilihd\n\
18225 tv.danmaku.bilibilihd:ijkservice\n\
30167 tv.danmaku.bili:web\n";
        let pids = parse_package_pids(ps, "tv.danmaku.bili");
        assert_eq!(
            pids,
            vec![
                (9920, "tv.danmaku.bili:download".into()),
                (24431, "tv.danmaku.bili".into()),
                (30167, "tv.danmaku.bili:web".into()),
            ]
        );
    }

    #[test]
    fn parses_media_metrics_codec_and_filters_by_uid_and_video_decoder() {
        let raw = "\
 2394: {codec, (12-28 18:14:26.304), (10265, 0, 10265), (android.media.mediacodec.codec=c2.qti.avc.decoder, android.media.mediacodec.encoder=0, android.media.mediacodec.height=1080, android.media.mediacodec.mime=video/avc, android.media.mediacodec.mode=video, android.media.mediacodec.playback-duration-sec=18, android.media.mediacodec.video.input.frames=540, android.media.mediacodec.width=1920)}\n\
 2395: {codec, (12-28 18:14:26.304), (10265, 0, 10265), (android.media.mediacodec.codec=c2.android.aac.decoder, android.media.mediacodec.encoder=0, android.media.mediacodec.mime=audio/mp4a-latm, android.media.mediacodec.mode=audio)}\n\
 2396: {codec, (12-28 18:14:26.304), (10265, 0, 10265), (android.media.mediacodec.codec=c2.qti.avc.encoder, android.media.mediacodec.encoder=1, android.media.mediacodec.height=1080, android.media.mediacodec.mime=video/avc, android.media.mediacodec.mode=video, android.media.mediacodec.width=1920)}\n\
 2448: {codec, (12-28 18:14:52.597), (10263, 0, 10263), (android.media.mediacodec.codec=c2.qti.av1.decoder, android.media.mediacodec.encoder=0, android.media.mediacodec.height=2160, android.media.mediacodec.mime=video/av01, android.media.mediacodec.mode=video, android.media.mediacodec.playback-duration-sec=21, android.media.mediacodec.video.input.frames=630, android.media.mediacodec.width=3840)}\n";
        let bili = parse_codec_metrics(raw, 10265);
        assert_eq!(bili.len(), 1);
        assert_eq!(bili[0].seq, 2394);
        assert_eq!(bili[0].width, 1920);
        assert_eq!(bili[0].height, 1080);
        assert_eq!(bili[0].codec_family(), "H.264（AVC）");
        assert!(bili[0].matches_codec("avc"));

        let gili = parse_codec_metrics(raw, 10263);
        assert_eq!(gili.len(), 1);
        assert_eq!(gili[0].width, 3840);
        assert_eq!(gili[0].height, 2160);
        assert_eq!(gili[0].codec_family(), "AV1");
        assert!(gili[0].matches_codec("av1"));
    }

    #[test]
    fn parses_media_session_audio_component_and_hardware() {
        let session = "\
  Sessions Stack - have 1 sessions:\n\
      package=tv.danmaku.bili\n\
      state=PlaybackState {state=PLAYING(3), position=2161, speed=1.0}\n";
        assert!(parse_media_session_playing(session, "tv.danmaku.bili"));
        assert!(!parse_media_session_playing(session, "io.github.giligili"));

        let audio = "  AudioPlaybackConfiguration piid:6471 type:android.media.AudioTrack u/pid:10265/24431 state:started attr:MEDIA\n";
        assert!(parse_audio_playing(audio, 10265));
        assert!(!parse_audio_playing(audio, 10263));

        assert_eq!(
            parse_resolved_component("priority=0 preferredOrder=0\ntv.danmaku.bili/.MainActivityV2\n"),
            Some("tv.danmaku.bili/.MainActivityV2".into())
        );
        assert_eq!(parse_resolved_component("No activity found"), None);

        let hw = parse_device_hardware(
            "brand=OnePlus\nmodel=PJE110\nsoc=SM8550\nrelease=17\nsdk=37\nmem_kib=15504544\n",
        );
        assert_eq!(
            hw.format_environment(Some((1264, 2780)), Some(60.0)),
            "OnePlus PJE110 (SM8550) · 16 GB · Android 17 · 1264×2780 · 60 Hz"
        );
    }
}
