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

pub(in crate::perf) fn distribution(values: impl IntoIterator<Item = f64>) -> Value {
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

pub(in crate::perf) fn parse_proc(text: &str) -> Option<(u64, u64)> {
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

pub(in crate::perf) fn parse_memory(text: &str) -> Value {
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

pub(in crate::perf) fn parse_bitmap_memory(text: &str) -> Value {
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

pub(in crate::perf) fn parse_gpu_image_bytes(text: &str) -> Option<u64> {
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

pub(in crate::perf) fn parse_display_size(text: &str) -> Option<(u32, u32)> {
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

pub(in crate::perf) fn parse_thermal(text: &str) -> Value {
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

pub(in crate::perf) fn parse_refresh(sf: &str, display: &str) -> Value {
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

pub(in crate::perf) fn parse_log_line(line: &str) -> Option<(f64, Value)> {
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
pub(in crate::perf) struct Logs {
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

    pub(in crate::perf) fn consume(&mut self, text: &str, baseline: bool) -> Vec<Value> {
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
