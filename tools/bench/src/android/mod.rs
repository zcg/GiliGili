pub mod adb;
pub mod flow;
pub mod frames;
pub mod home_scroll;
pub mod inspect;
pub mod journey;
pub mod parse;
pub mod sample;
#[cfg(test)]
mod tests;
pub mod trace;

pub use adb::{ACTIVITY, Device, PACKAGE, Target, valid_serial};
pub use inspect::{allocate, private_file};
pub use parse::{
    Logs, distribution, parse_bitmap_memory, parse_display_size, parse_gpu_image_bytes, parse_log_line,
    parse_memory, parse_proc, parse_refresh, parse_thermal,
};

use crate::{
    core::{metrics, process},
    platform::install_interrupt_handler,
    report::perf::Round,
};
use anyhow::{Context, Result, ensure};
use clap::{Args, Subcommand};
use serde_json::Value;
use std::{
    io::{self, Write},
    time::Instant,
};

pub const PLAYBACK_PROMPT: &str = "请在测试设备上开始播放 ";

#[derive(Args)]
pub struct Options {
    #[command(subcommand)]
    action: Action,
}

#[derive(Subcommand)]
enum Action {
    #[command(about = "离线首页浏览与快速滚动性能测试")]
    HomeScroll(home_scroll::Options),
    #[command(about = "多轮页面流转内存基准测试")]
    Flow(flow::Options),
    #[command(about = "回放指定历史记录并采样")]
    Journey(journey::Options),
    #[command(about = "采集或分析 Perfetto 跟踪")]
    Trace(trace::Options),
    #[command(about = "单独测量冷启动或热启动（私有诊断）")]
    Startup(inspect::Startup),
    #[command(about = "采样当前应用状态（私有诊断）")]
    Sample(inspect::Sampling),
    #[command(about = "持续采样并保留中间记录（私有诊断）")]
    Monitor(inspect::Sampling),
}

pub fn run(options: Options) -> Result<()> {
    install_interrupt_handler()?;
    match options.action {
        Action::HomeScroll(opts) => home_scroll::run(opts),
        Action::Flow(opts) => flow::run(opts),
        Action::Journey(opts) => journey::run(opts),
        Action::Trace(opts) => trace::run(opts),
        Action::Startup(opts) => inspect::startup(opts),
        Action::Sample(opts) => inspect::sample(opts, false),
        Action::Monitor(opts) => inspect::sample(opts, true),
    }
}

pub struct Info {
    pub label: String,
    pub sdk: Option<u32>,
    pub cores: Option<u32>,
    pub version: Option<String>,
    pub code: Option<u64>,
}

impl Info {
    pub fn read(device: &Device) -> Result<Self> {
        let label = device.verify()?;
        let sdk = device
            .read(&["shell", "getprop", "ro.build.version.sdk"])
            .trim()
            .parse()
            .ok();
        let cores = device
            .read(&["shell", "getconf", "_NPROCESSORS_ONLN"])
            .trim()
            .parse()
            .ok();
        let (version, code) = parse::version(&device.read(&["shell", "dumpsys", "package", PACKAGE]));
        Ok(Self { label, sdk, cores, version, code })
    }

    pub fn profile(&self, engine: &str) -> String {
        let target = match self.label.as_str() {
            "GiliGiliPhone" => "avd-phone",
            "GiliGiliTablet" => "avd-tablet",
            "GiliGiliTV" => "avd-tv",
            _ => "ace3",
        };
        format!("android-{target}-{engine}")
    }
}

pub fn aggregate(rows: &[Value]) -> Result<Round> {
    let measured = rows.iter().filter(|row| row["baseline"] != true);
    let fallback = measured.clone().all(|row| row["state_changed"] == true);
    let cpu = |only_proc: bool| {
        metrics::median(
            measured
                .clone()
                .filter(|row| fallback || row["state_changed"] != true)
                .filter(|row| !only_proc || row["cpu"]["source"] == "proc")
                .filter_map(|row| row["cpu"]["single_core_percent"].as_f64()),
        )
    };
    let cpu = cpu(true).or_else(|| cpu(false)).context("缺少 CPU 样本")?;
    let memory_mb = metrics::median(measured.filter_map(|row| {
        let kib = row["memory"]["pss_kib"].as_f64()?;
        Some(kib * 1024.0 / 1_000_000.0)
    }))
    .context("缺少内存样本")?;
    let mut round = Round::default();
    round.add("CPU %", (cpu * 1e4).round_ties_even() / 1e4);
    round.add("Memory MB", (memory_mb * 1e4).round_ties_even() / 1e4);
    Ok(round)
}

pub fn cool_down(device: &Device, limit: u8, timeout: f64) -> Result<()> {
    let start = Instant::now();
    while device.thermal()["status"]
        .as_u64()
        .is_some_and(|status| status > u64::from(limit))
    {
        let remaining = timeout - start.elapsed().as_secs_f64();
        ensure!(remaining > 0.0, "设备热状态仍超过允许值");
        process::sleep(remaining.min(2.0))?;
    }
    Ok(())
}

pub fn playback(
    d: &Device,
    playback_url: Option<&str>,
    prompt_stderr: bool,
    wait_playback: f64,
    url: &str,
    opening: bool,
) -> Result<Option<f64>> {
    let mut logs = Logs::default();
    if let Some(pid) = d.pid() {
        logs.advance(&d.logs(pid));
    }
    d.stop()?;
    if let Some(link) = playback_url {
        d.start_url(link)?;
    } else {
        d.start(false)?;
        let prompt = format!("{PLAYBACK_PROMPT}{url}");
        if prompt_stderr {
            eprintln!("{prompt}");
        } else {
            let mut out = io::stdout().lock();
            writeln!(out, "{prompt}")?;
            out.flush()?;
        }
    }
    let start = Instant::now();
    loop {
        if let Some(pid) = d.pid() {
            let events = logs.consume(&d.logs(pid), false);
            if opening {
                if let Some(latency) = events.iter().find_map(|event| {
                    event["latency_ms"]
                        .as_f64()
                        .or_else(|| event["first_frame_ms"].as_f64())
                }) {
                    return Ok(Some(latency));
                }
            } else if (logs.state["phase"] == "ready" && logs.state["playing"] == true)
                || (logs.state["playing"] != false
                    && events.iter().any(|event| event["kind"] == "first_frame"))
            {
                return Ok(None);
            }
        }
        let remaining = wait_playback - start.elapsed().as_secs_f64();
        ensure!(remaining > 0.0, "等待播放超时");
        process::sleep(remaining.min(0.5))?;
    }
}
