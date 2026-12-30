use crate::{
    android::{
        Device, Target,
        adb::{AndroidApp, BILIBILI_PACKAGE, PACKAGE},
        cool_down,
        frames::Frames,
        parse::{CodecMetric, TreeSnapshot, parse_display_size},
    },
    core::{
        TargetName, Video, git_commit,
        metrics::{median, megabytes},
        nonnegative, package_mb, process,
    },
    platform::{self, check_interrupted},
    report::showcase::{
        ANDROID_CLIENTS, Benchmark, Client, HOME_SAMPLE_SECS, HOME_SETTLE_SECS, PLAY_SAMPLE_SECS,
        PLAY_SETTLE_SECS, PlaybackTiming, ScrollUsage, Usage,
    },
};
use anyhow::{Context, Result, bail, ensure};
use chrono::Local;
use clap::{Args, Subcommand, ValueEnum};
use std::{
    collections::HashMap,
    fs,
    io::{self, BufRead, IsTerminal},
    path::PathBuf,
    time::Instant,
};

const SAMPLE_INTERVAL_SECS: f64 = 1.0;
const PLAYBACK_WAIT_SECS: f64 = 45.0;
const SCROLL_WARMUP_SECS: f64 = 4.0;
const SCROLL_SWIPES: usize = 12;
const SCROLL_SWIPE_MS: u32 = 260;
const SCROLL_PAUSE_SECS: f64 = 0.85;

#[derive(Subcommand)]
pub enum Scenario {
    #[command(about = "运行 GiliGili 与哔哩哔哩官方完整对比测试并导出 Markdown 报告与 PNG 图表")]
    Run(RunOptions),
    #[command(about = "冷启动耗时对比（am start -W TotalTime）")]
    ColdStart(AppArgs),
    #[command(about = "首页静置稳态 CPU 和全部进程 PSS 内存对比")]
    Home(HomeArgs),
    #[command(
        name = "online-1080p",
        about = "1080p 在线播放稳态 CPU 和全部进程 PSS 内存对比"
    )]
    Daily(VideoArgs),
    #[command(about = "4K 在线播放稳态 CPU 和全部进程 PSS 内存对比")]
    Stress(VideoArgs),
    #[command(about = "首页连续滑动流畅度（帧耗时 P95、卡顿率、CPU、内存）对比")]
    Scroll(AppArgs),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
pub enum CodecExpectation {
    #[default]
    Avc,
    Hevc,
    Av1,
    Auto,
}

impl CodecExpectation {
    fn key(self) -> Option<&'static str> {
        match self {
            Self::Avc => Some("avc"),
            Self::Hevc => Some("hevc"),
            Self::Av1 => Some("av1"),
            Self::Auto => None,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Avc => "H.264（AVC）",
            Self::Hevc => "H.265（HEVC）",
            Self::Av1 => "AV1",
            Self::Auto => "自动匹配",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Load {
    Daily,
    FourK,
}

impl Load {
    fn label(self) -> &'static str {
        match self {
            Self::Daily => "1080p",
            Self::FourK => "4K",
        }
    }

    fn matches(self, width: u32, height: u32) -> bool {
        let (long, short) = (width.max(height), width.min(height));
        match self {
            Self::Daily => short == 1080 && long <= 1920,
            Self::FourK => short == 2160 && long <= 4096,
        }
    }

    fn validate(self, width: u32, height: u32) -> Result<()> {
        ensure!(
            self.matches(width, height),
            "要求 {}，实际解码 {width}×{height}",
            self.label()
        );
        Ok(())
    }
}

fn app_override(value: &str) -> Result<(TargetName, PathBuf), String> {
    let (name, path) = value.split_once('=').ok_or("expected NAME=PATH")?;
    if path.trim().is_empty() {
        return Err("path cannot be empty".into());
    }
    let target = TargetName::from_str(name, false)?;
    if !matches!(target, TargetName::Giligili | TargetName::Bilibili) {
        return Err("Android showcase only supports giligili and bilibili".into());
    }
    Ok((target, PathBuf::from(path)))
}

#[derive(Args)]
pub struct DeviceCommon {
    #[command(flatten)]
    target: Target,
    #[arg(long, default_value = PACKAGE, help = "GiliGili Android 包名")]
    giligili_package: String,
    #[arg(long, default_value = BILIBILI_PACKAGE, help = "官方哔哩哔哩 Android 包名")]
    bilibili_package: String,
    #[arg(long, value_parser = clap::value_parser!(u8).range(0..=6), default_value_t = 0, help = "轮次开始前允许的最高热状态等级")]
    max_thermal: u8,
    #[arg(long, value_parser = nonnegative, default_value_t = 60.0, help = "等待设备降温的最长时长（秒）")]
    thermal_wait: f64,
    #[arg(long, value_parser = nonnegative, default_value_t = 3.0, help = "每轮之间的冷却间隔（秒）")]
    cooldown: f64,
}

#[derive(Args)]
pub struct AppArgs {
    #[command(flatten)]
    common: DeviceCommon,
    #[arg(
        long,
        value_enum,
        value_delimiter = ',',
        default_value = "giligili,bilibili",
        help = "被测客户端（支持 giligili,bilibili）"
    )]
    targets: Vec<TargetName>,
    #[arg(long, default_value_t = 1, value_parser = clap::value_parser!(u32).range(1..=100))]
    runs: u32,
}

#[derive(Args)]
pub struct HomeArgs {
    #[command(flatten)]
    apps: AppArgs,
    #[arg(long, default_value_t = HOME_SAMPLE_SECS, value_parser = clap::value_parser!(u64).range(1..=600), help = "稳态采样时长（秒）")]
    seconds: u64,
}

#[derive(Args)]
pub struct VideoArgs {
    #[command(flatten)]
    apps: AppArgs,
    #[arg(long, default_value_t = PLAY_SAMPLE_SECS, value_parser = clap::value_parser!(u64).range(1..=600), help = "播放采样时长（秒）")]
    seconds: u64,
    #[arg(long)]
    bvid: String,
    #[arg(long, value_enum, default_value_t = CodecExpectation::Avc, help = "校验视频编码（avc / hevc / av1 / auto）")]
    codec: CodecExpectation,
    #[arg(long, help = "手动在手机上确认画质、编码并关闭弹幕后按回车开始采样")]
    guided: bool,
    #[arg(long, help = "跳过基于 dumpsys media.metrics 的解码分辨率与编码核验")]
    allow_unverified_stream: bool,
}

#[derive(Args)]
pub struct RunOptions {
    #[command(flatten)]
    common: DeviceCommon,
    #[arg(
        long,
        help = "从已有 Android benchmark.json 复用哔哩哔哩官方数据，仅重测 GiliGili"
    )]
    baseline: Option<PathBuf>,
    #[arg(long, default_value_t = 3, value_parser = clap::value_parser!(u32).range(1..=100))]
    runs: u32,
    #[arg(long, help = format!("覆盖首页和播放采样时长（默认首页 {HOME_SAMPLE_SECS} 秒，播放 {PLAY_SAMPLE_SECS} 秒）"), value_parser = clap::value_parser!(u64).range(1..=600))]
    seconds: Option<u64>,
    #[arg(long, default_value = "BV1GJ411x7h7", help = "1080p 片源 BV 号")]
    daily: String,
    #[arg(long, default_value = "BV1R1e4zKEh1", help = "4K 片源 BV 号")]
    four_k: String,
    #[arg(long, value_enum, default_value_t = CodecExpectation::Avc, help = "要求视频解码编码（avc / hevc / av1 / auto）")]
    codec: CodecExpectation,
    #[arg(long, help = "手动在手机上确认画质、编码并关闭弹幕后按回车开始采样")]
    guided: bool,
    #[arg(long, help = "跳过首页连续滑动流畅度测试，仅测 8 项核心指标")]
    no_scroll: bool,
    #[arg(long, help = "跳过基于 dumpsys media.metrics 的解码分辨率与编码核验")]
    allow_unverified_stream: bool,
    #[arg(long, value_name = "NAME=PATH", value_parser = app_override, help = "可选：覆盖安装包 APK 路径（默认直接统计设备上已安装 APK 大小）")]
    package: Vec<(TargetName, PathBuf)>,
    #[arg(
        long,
        default_value = "outputs/bench/android",
        help = "保存 benchmark.json、BENCHMARK.md 和 screenshot/benchmark.png 的目录"
    )]
    out: PathBuf,
}

struct ResolvedTarget {
    name: TargetName,
    app: AndroidApp,
}

fn validate_targets(targets: &[TargetName]) -> Result<Vec<TargetName>> {
    ensure!(!targets.is_empty(), "至少需要指定一个测试对象");
    let mut deduped = Vec::new();
    for &t in targets {
        ensure!(
            matches!(t, TargetName::Giligili | TargetName::Bilibili),
            "Android 对比仅支持 giligili 和 bilibili，收到 {t}"
        );
        if !deduped.contains(&t) {
            deduped.push(t);
        }
    }
    Ok(deduped)
}

fn resolve_targets(
    device: &Device,
    common: &DeviceCommon,
    names: &[TargetName],
) -> Result<Vec<ResolvedTarget>> {
    let names = validate_targets(names)?;
    let mut resolved = Vec::with_capacity(names.len());
    for name in names {
        let package = match name {
            TargetName::Giligili => &common.giligili_package,
            TargetName::Bilibili => &common.bilibili_package,
            _ => unreachable!(),
        };
        let app = device.resolve_app(package)?;
        resolved.push(ResolvedTarget { name, app });
    }
    Ok(resolved)
}

fn confirm_enter() -> Result<()> {
    let mut line = String::new();
    io::stdin().lock().read_line(&mut line)?;
    check_interrupted()
}

fn video_url_for(target: TargetName, video: &Video) -> String {
    match target {
        TargetName::Giligili => format!("https://www.bilibili.com/video/{}", video.bvid()),
        _ => format!("bilibili://video/{}", video.bvid()),
    }
}

fn tree_cpu_percent(prev: &TreeSnapshot, curr: &TreeSnapshot, hz: u64) -> Option<f64> {
    let wall_s = curr.uptime_s? - prev.uptime_s?;
    if wall_s <= 0.0 || curr.procs.is_empty() || hz == 0 {
        return None;
    }
    let prev_map: HashMap<(u32, u64), u64> =
        prev.procs.iter().map(|p| ((p.pid, p.start_ticks), p.ticks)).collect();
    let prev_uptime = prev.uptime_s?;
    let mut delta_ticks: u64 = 0;
    let mut matched = false;
    for proc in &curr.procs {
        if let Some(&before) = prev_map.get(&(proc.pid, proc.start_ticks)) {
            if proc.ticks >= before {
                delta_ticks = delta_ticks.saturating_add(proc.ticks - before);
                matched = true;
            }
        } else if (proc.start_ticks as f64 / hz as f64) >= prev_uptime {
            delta_ticks = delta_ticks.saturating_add(proc.ticks);
            matched = true;
        }
    }
    matched.then(|| delta_ticks as f64 / (hz as f64 * wall_s) * 100.0)
}

fn tree_memory_mb(snapshot: &TreeSnapshot) -> Option<f64> {
    let kib = snapshot.total_pss_kib?;
    Some(kib as f64 * 1024.0 / 1_000_000.0)
}

fn sample_steady(
    device: &Device,
    app: &AndroidApp,
    hz: u64,
    seconds: u64,
    verify_playback: bool,
) -> Result<Usage> {
    let mut prev = device.sample_app_tree(&app.package)?;
    ensure!(prev.screen_on, "采样开始时屏幕未点亮");
    ensure!(
        prev.focused_package.as_deref() == Some(app.package.as_str()),
        "采样开始时 {} 未处于前台（当前 {:?}）",
        app.package,
        prev.focused_package
    );
    ensure!(prev.process_count > 0, "未检测到 {} 运行进程", app.package);

    let mut cpu_samples = Vec::new();
    let mut mem_samples = Vec::new();
    if let Some(mb) = tree_memory_mb(&prev) {
        mem_samples.push(mb);
    }

    let origin = Instant::now();
    let total = seconds as f64;
    let mut next_t = SAMPLE_INTERVAL_SECS;
    while origin.elapsed().as_secs_f64() < total {
        check_interrupted()?;
        let wait = (next_t.min(total) - origin.elapsed().as_secs_f64()).max(0.0);
        if wait > 0.0 {
            process::sleep(wait)?;
        }
        let curr = device.sample_app_tree(&app.package)?;
        ensure!(curr.screen_on, "采样期间屏幕熄灭");
        ensure!(
            curr.focused_package.as_deref() == Some(app.package.as_str()),
            "采样期间 {} 离开前台（当前 {:?}）",
            app.package,
            curr.focused_package
        );
        ensure!(curr.process_count > 0, "采样期间 {} 进程退出", app.package);
        if verify_playback {
            ensure!(
                device.app_media_active(&app.package, app.uid)?,
                "采样期间 {} 播放中断或未处于播放状态",
                app.package
            );
        }
        if let Some(cpu) = tree_cpu_percent(&prev, &curr, hz) {
            cpu_samples.push(cpu);
        }
        if let Some(mb) = tree_memory_mb(&curr) {
            mem_samples.push(mb);
        }
        prev = curr;
        next_t += SAMPLE_INTERVAL_SECS;
    }

    let cpu = median(cpu_samples.into_iter()).context("缺少有效的 CPU 进程树样本")?;
    let memory_mb = median(mem_samples.into_iter()).context("缺少有效的 PSS 进程树内存样本")?;
    Ok(Usage { cpu, memory_mb })
}

fn measure_cold_start(device: &Device, app: &AndroidApp) -> Result<f64> {
    device.wake_screen()?;
    device.stop_app(&app.package)?;
    process::sleep(1.5)?;
    let launch = device.start_app(&app.launcher_activity)?;
    ensure!(launch["status"] == "ok", "{} 启动失败：{launch}", app.package);
    ensure!(
        launch["launch_state"] == "cold",
        "{} 非冷启动（状态 {}）",
        app.package,
        launch["launch_state"]
    );
    let total_ms = launch["total_ms"].as_f64().context("am start 未返回 TotalTime")?;
    ensure!(total_ms > 0.0, "无效的冷启动耗时 {total_ms}");
    let pids = device.app_pids(&app.package)?;
    ensure!(!pids.is_empty(), "启动后未找到 {} 进程", app.package);
    let _ = device.stop_app(&app.package);
    Ok(total_ms / 1000.0)
}

fn measure_home(device: &Device, app: &AndroidApp, hz: u64, seconds: u64) -> Result<Usage> {
    device.wake_screen()?;
    device.stop_app(&app.package)?;
    process::sleep(1.0)?;
    let launch = device.start_app(&app.launcher_activity)?;
    ensure!(launch["status"] == "ok", "{} 启动失败", app.package);
    eprintln!("等待 {HOME_SETTLE_SECS} 秒后采样 {seconds} 秒…");
    process::sleep(HOME_SETTLE_SECS as f64)?;
    let res = sample_steady(device, app, hz, seconds, false);
    let _ = device.stop_app(&app.package);
    res
}

fn wait_for_playback_active(device: &Device, app: &AndroidApp) -> Result<()> {
    let start = Instant::now();
    while start.elapsed().as_secs_f64() < PLAYBACK_WAIT_SECS {
        check_interrupted()?;
        if device.app_media_active(&app.package, app.uid)? {
            return Ok(());
        }
        process::sleep(0.5)?;
    }
    bail!(
        "等待 {} 起播超时（{}s）；若需手动跳过弹窗/选画质请加 --guided",
        app.package,
        PLAYBACK_WAIT_SECS as u64
    )
}

fn pick_primary_codec(metrics: &[CodecMetric], since_seq: u64) -> Option<CodecMetric> {
    metrics
        .iter()
        .filter(|m| m.seq > since_seq && m.input_frames > 0)
        .max_by_key(|m| (m.playback_duration_s, m.input_frames, m.seq))
        .cloned()
}

fn verify_stream_metric(
    metric: Option<&CodecMetric>,
    load: Load,
    codec: CodecExpectation,
    allow_unverified: bool,
) -> Result<Option<String>> {
    if let Some(m) = metric {
        load.validate(m.width, m.height)?;
        if let Some(expected) = codec.key() {
            ensure!(
                m.matches_codec(expected),
                "要求 {} 编码，实际解码为 {}（{}，{}×{}）",
                codec.label(),
                m.codec_family(),
                m.mime,
                m.width,
                m.height
            );
        }
        return Ok(Some(m.codec_family().to_owned()));
    }
    ensure!(
        allow_unverified,
        "未在 dumpsys media.metrics 中读取到本次播放的解码器记录；如设备限制遥测请加 --allow-unverified-stream"
    );
    Ok(None)
}

#[derive(Clone, Copy)]
struct PlaybackConfig {
    hz: u64,
    seconds: u64,
    codec: CodecExpectation,
    guided: bool,
    allow_unverified: bool,
}

fn measure_playback(
    device: &Device,
    target: &ResolvedTarget,
    video: &Video,
    load: Load,
    cfg: PlaybackConfig,
) -> Result<(Usage, Option<String>)> {
    let view_component = target
        .app
        .view_activity
        .as_deref()
        .with_context(|| format!("无法解析 {} 的视频链接接收 Activity", target.app.package))?;
    let url = video_url_for(target.name, video);

    loop {
        device.wake_screen()?;
        device.stop_app(&target.app.package)?;
        process::sleep(1.0)?;
        let before_seq = device
            .app_codec_metrics(target.app.uid)
            .unwrap_or_default()
            .into_iter()
            .map(|m| m.seq)
            .max()
            .unwrap_or(0);

        eprintln!("{} · {} · {}", target.name, video.bvid(), load.label());
        device.start_app_view(view_component, &url)?;
        if cfg.guided {
            eprintln!(
                "请在 {} 确认 {}、{}编码且关闭弹幕正在播放后按回车开始采样…",
                target.name,
                load.label(),
                cfg.codec.label()
            );
            confirm_enter()?;
        } else {
            wait_for_playback_active(device, &target.app)?;
        }

        eprintln!("等待 {PLAY_SETTLE_SECS} 秒后采样 {} 秒…", cfg.seconds);
        process::sleep(PLAY_SETTLE_SECS as f64)?;
        let usage = sample_steady(device, &target.app, cfg.hz, cfg.seconds, !cfg.guided);
        let _ = device.stop_app(&target.app.package);
        let usage = usage?;

        process::sleep(0.35)?;
        let after_metrics = device.app_codec_metrics(target.app.uid).unwrap_or_default();
        let primary = pick_primary_codec(&after_metrics, before_seq);
        match verify_stream_metric(primary.as_ref(), load, cfg.codec, cfg.allow_unverified) {
            Ok(observed_codec) => return Ok((usage, observed_codec)),
            Err(err) if cfg.guided && io::stdin().is_terminal() => {
                eprintln!("{err:#}。请调整画质/编码后按回车重试本轮（Ctrl+C 中止）。");
                confirm_enter()?;
            }
            Err(err) => return Err(err),
        }
    }
}

fn measure_scroll(
    device: &Device,
    app: &AndroidApp,
    hz: u64,
    display: (u32, u32),
    refresh_hz: Option<f64>,
) -> Result<ScrollUsage> {
    let (width, height) = display;
    let x = width / 2;
    let y1 = height * 78 / 100;
    let y2 = height * 24 / 100;
    let swipe_cmd = [
        "shell",
        "input",
        "swipe",
        &x.to_string(),
        &y1.to_string(),
        &x.to_string(),
        &y2.to_string(),
        &SCROLL_SWIPE_MS.to_string(),
    ];

    device.wake_screen()?;
    device.stop_app(&app.package)?;
    process::sleep(1.0)?;
    let launch = device.start_app(&app.launcher_activity)?;
    ensure!(launch["status"] == "ok", "{} 启动失败", app.package);
    process::sleep(SCROLL_WARMUP_SECS)?;

    device.reset_app_gfxinfo(&app.package)?;
    let mut frames = Frames::default();
    let _ = frames.collect(&device.app_gfxinfo(&app.package)?, refresh_hz, true);

    let mut prev = device.sample_app_tree(&app.package)?;
    ensure!(prev.screen_on, "滑动开始时屏幕未点亮");
    ensure!(
        prev.focused_package.as_deref() == Some(app.package.as_str()),
        "滑动开始时 {} 未处于前台",
        app.package
    );

    let mut cpu_samples = Vec::new();
    let mut mem_samples = Vec::new();
    if let Some(mb) = tree_memory_mb(&prev) {
        mem_samples.push(mb);
    }
    let mut all_durations = Vec::new();
    let mut classified_total: u64 = 0;
    let mut missed_total: u64 = 0;

    let result = (|| -> Result<ScrollUsage> {
        for idx in 1..=SCROLL_SWIPES {
            check_interrupted()?;
            device.capture(&swipe_cmd)?;
            process::sleep(SCROLL_PAUSE_SECS)?;
            if idx % 2 == 0 || idx == SCROLL_SWIPES {
                let gfx = device.app_gfxinfo(&app.package)?;
                let batch = frames.collect(&gfx, refresh_hz, false);
                all_durations.extend(batch.durations_ms);
                classified_total += batch.classified;
                missed_total += batch.missed;

                let curr = device.sample_app_tree(&app.package)?;
                ensure!(curr.screen_on, "滑动期间屏幕熄灭");
                ensure!(
                    curr.focused_package.as_deref() == Some(app.package.as_str()),
                    "滑动期间 {} 离开前台",
                    app.package
                );
                if let Some(cpu) = tree_cpu_percent(&prev, &curr, hz) {
                    cpu_samples.push(cpu);
                }
                if let Some(mb) = tree_memory_mb(&curr) {
                    mem_samples.push(mb);
                }
                prev = curr;
            }
        }
        ensure!(
            classified_total > 0 && !all_durations.is_empty(),
            "滑动期间未采集到有效帧数据"
        );
        all_durations.sort_by(f64::total_cmp);
        let p95_idx = (all_durations.len() - 1) as f64 * 0.95;
        let lo = all_durations[p95_idx.floor() as usize];
        let hi = all_durations[p95_idx.ceil() as usize];
        let frame_p95_ms = lo + (hi - lo) * p95_idx.fract();
        let jank_percent = missed_total as f64 / classified_total as f64 * 100.0;
        let cpu = median(cpu_samples.into_iter()).context("缺少滑动 CPU 样本")?;
        let memory_mb = median(mem_samples.into_iter()).context("缺少滑动内存样本")?;
        Ok(ScrollUsage { cpu, memory_mb, frame_p95_ms, jank_percent })
    })();
    let _ = device.stop_app(&app.package);
    result
}

fn run_single_rounds(
    device: &Device,
    common: &DeviceCommon,
    targets: &[ResolvedTarget],
    runs: u32,
    mut measure: impl FnMut(&ResolvedTarget) -> Result<String>,
) -> Result<()> {
    for round in 1..=runs {
        for target in targets {
            check_interrupted()?;
            if round > 1 {
                process::sleep(common.cooldown)?;
            }
            cool_down(device, common.max_thermal, common.thermal_wait)?;
            let summary = measure(target).with_context(|| format!("{} 第 {round} 轮", target.name))?;
            println!("{} · {round}/{runs}    {summary}", target.name);
        }
    }
    Ok(())
}

fn run_suite(options: RunOptions) -> Result<()> {
    ensure!(!options.guided || io::stdin().is_terminal(), "手动确认模式需要交互式终端");
    let daily = Video::from_bvid(&options.daily)?;
    let four_k = Video::from_bvid(&options.four_k)?;
    let device = Device::new(&options.common.target)?;
    let _label = device.verify()?;
    let hz = device.tick_hz().context("无法读取设备 CLK_TCK")?;
    let display = parse_display_size(&device.capture(&["shell", "wm", "size"])?)
        .context("无法读取设备屏幕分辨率")?;
    let refresh_hz = device.refresh()["hz"].as_f64().map(|v| (v * 10.0).round() / 10.0);
    let hardware = device.device_hardware()?;
    let environment = hardware.format_environment(Some(display), refresh_hz);

    let selected: Vec<TargetName> = if options.baseline.is_some() {
        vec![TargetName::Giligili]
    } else {
        ANDROID_CLIENTS.iter().map(|c| c.0).collect()
    };
    let targets = resolve_targets(&device, &options.common, &selected)?;
    let home_seconds = options.seconds.unwrap_or(HOME_SAMPLE_SECS);
    let play_seconds = options.seconds.unwrap_or(PLAY_SAMPLE_SECS);

    let mut pkg_overrides = HashMap::new();
    for (name, path) in &options.package {
        ensure!(
            pkg_overrides.insert(*name, path.as_path()).is_none(),
            "重复指定 {name} 安装包路径"
        );
    }

    let mut clients = Vec::new();
    for t in &targets {
        let pkg_mb = if let Some(path) = pkg_overrides.get(&t.name) {
            Some(package_mb(path)?)
        } else {
            t.app.apk_bytes.map(megabytes)
        };
        clients.push(Client {
            name: t.name,
            version: t.app.version.clone(),
            package_id: Some(t.app.package.clone()),
            package_mb: pkg_mb,
            cold_s: Vec::new(),
            tab_s: Vec::new(),
            home: Vec::new(),
            playback_timing: Some(PlaybackTiming { warmup: PLAY_SETTLE_SECS, seconds: play_seconds }),
            danmaku_off_verified: false,
            danmaku: None,
            daily: Vec::new(),
            four_k: Vec::new(),
            scroll: (!options.no_scroll).then(Vec::new),
        });
    }

    let mut result = Benchmark {
        platform: Some("android".into()),
        commit: git_commit().ok(),
        window_size: Some([display.0, display.1]),
        memory_metric: Some("android_tree_pss_mb".into()),
        environment,
        date: Local::now().format("%Y-%m-%d").to_string(),
        daily: options.daily,
        four_k: options.four_k,
        codec: options.codec.label().to_owned(),
        chrome_extensions: None,
        seconds: home_seconds,
        clients,
    };

    if let Some(baseline_path) = options.baseline.as_deref() {
        let baseline = Benchmark::read(baseline_path)?;
        result.reuse_comparisons(baseline, options.runs as usize)?;
    }

    fn find_client(clients: &mut [Client], name: TargetName) -> Result<&mut Client> {
        clients.iter_mut().find(|c| c.name == name).context("未识别的测试对象")
    }

    run_single_rounds(&device, &options.common, &targets, options.runs, |t| {
        let cold = measure_cold_start(&device, &t.app)?;
        find_client(&mut result.clients, t.name)?.cold_s.push(cold);
        Ok(format!("冷启动 {cold:.3} s"))
    })?;

    run_single_rounds(&device, &options.common, &targets, options.runs, |t| {
        let stats = measure_home(&device, &t.app, hz, home_seconds)?;
        find_client(&mut result.clients, t.name)?.home.push(stats);
        Ok(format!("首页 {stats}"))
    })?;

    let mut observed_codec: Option<String> = None;
    let mut all_verified = true;
    let play_cfg = PlaybackConfig {
        hz,
        seconds: play_seconds,
        codec: options.codec,
        guided: options.guided,
        allow_unverified: options.allow_unverified_stream,
    };
    for (load, video) in [(Load::Daily, &daily), (Load::FourK, &four_k)] {
        run_single_rounds(&device, &options.common, &targets, options.runs, |t| {
            let (stats, detected) = measure_playback(&device, t, video, load, play_cfg)?;
            if let Some(family) = detected {
                if let Some(prev) = observed_codec.as_deref() {
                    ensure!(
                        prev == family || options.allow_unverified_stream,
                        "各轮/各端实际解码编码不一致：{prev} vs {family}"
                    );
                } else {
                    observed_codec = Some(family);
                }
            } else {
                all_verified = false;
            }
            let c = find_client(&mut result.clients, t.name)?;
            if load == Load::Daily {
                c.daily.push(stats);
            } else {
                c.four_k.push(stats);
            }
            Ok(format!("{} {stats}", load.label()))
        })?;
    }

    if !options.no_scroll {
        run_single_rounds(&device, &options.common, &targets, options.runs, |t| {
            let stats = measure_scroll(&device, &t.app, hz, display, refresh_hz)?;
            find_client(&mut result.clients, t.name)?
                .scroll
                .as_mut()
                .context("缺少首页滑动容器")?
                .push(stats);
            Ok(format!("首页滑动 {stats}"))
        })?;
    }

    if let Some(family) = observed_codec {
        result.codec = family;
    }
    for t in &targets {
        find_client(&mut result.clients, t.name)?.danmaku_off_verified = options.guided && all_verified;
    }

    result.validate_android()?;
    fs::create_dir_all(&options.out)?;
    let json_path = options.out.join("benchmark.json");
    fs::write(&json_path, serde_json::to_vec_pretty(&result)?)?;
    println!("{}", json_path.display());
    result.write(&options.out)
}

pub fn run(scenario: Scenario) -> Result<()> {
    platform::install_interrupt_handler()?;
    match scenario {
        Scenario::Run(options) => run_suite(options),
        Scenario::ColdStart(args) => {
            let device = Device::new(&args.common.target)?;
            let targets = resolve_targets(&device, &args.common, &args.targets)?;
            run_single_rounds(&device, &args.common, &targets, args.runs, |t| {
                let cold = measure_cold_start(&device, &t.app)?;
                Ok(format!("冷启动 {cold:.3} s"))
            })
        }
        Scenario::Home(args) => {
            let device = Device::new(&args.apps.common.target)?;
            let hz = device.tick_hz().context("无法读取设备 CLK_TCK")?;
            let targets = resolve_targets(&device, &args.apps.common, &args.apps.targets)?;
            run_single_rounds(&device, &args.apps.common, &targets, args.apps.runs, |t| {
                let stats = measure_home(&device, &t.app, hz, args.seconds)?;
                Ok(format!("首页 {stats}"))
            })
        }
        Scenario::Daily(args) => run_video(args, Load::Daily),
        Scenario::Stress(args) => run_video(args, Load::FourK),
        Scenario::Scroll(args) => {
            let device = Device::new(&args.common.target)?;
            let hz = device.tick_hz().context("无法读取设备 CLK_TCK")?;
            let display = parse_display_size(&device.capture(&["shell", "wm", "size"])?)
                .context("无法读取设备屏幕分辨率")?;
            let refresh_hz = device.refresh()["hz"].as_f64().map(|v| (v * 10.0).round() / 10.0);
            let targets = resolve_targets(&device, &args.common, &args.targets)?;
            run_single_rounds(&device, &args.common, &targets, args.runs, |t| {
                let stats = measure_scroll(&device, &t.app, hz, display, refresh_hz)?;
                Ok(format!("首页滑动 {stats}"))
            })
        }
    }
}

fn run_video(args: VideoArgs, load: Load) -> Result<()> {
    ensure!(!args.guided || io::stdin().is_terminal(), "手动确认模式需要交互式终端");
    let video = Video::from_bvid(&args.bvid)?;
    let device = Device::new(&args.apps.common.target)?;
    let hz = device.tick_hz().context("无法读取设备 CLK_TCK")?;
    let targets = resolve_targets(&device, &args.apps.common, &args.apps.targets)?;
    let play_cfg = PlaybackConfig {
        hz,
        seconds: args.seconds,
        codec: args.codec,
        guided: args.guided,
        allow_unverified: args.allow_unverified_stream,
    };
    run_single_rounds(&device, &args.apps.common, &targets, args.apps.runs, |t| {
        let (stats, codec) = measure_playback(&device, t, &video, load, play_cfg)?;
        let codec_note = codec.map_or_else(String::new, |c| format!(" · {c}"));
        Ok(format!("{}    {stats}{codec_note}", load.label()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::android::parse::ProcTicks;

    #[test]
    fn tree_cpu_percent_aggregates_multi_process_deltas_and_new_children() {
        let prev = TreeSnapshot {
            uptime_s: Some(100.0),
            screen_on: true,
            focused_package: Some("tv.danmaku.bili".into()),
            procs: vec![
                ProcTicks { pid: 100, ticks: 500, start_ticks: 1000 },
                ProcTicks { pid: 101, ticks: 200, start_ticks: 1010 },
            ],
            total_pss_kib: Some(500_000),
            process_count: 2,
        };
        let curr = TreeSnapshot {
            uptime_s: Some(102.0),
            screen_on: true,
            focused_package: Some("tv.danmaku.bili".into()),
            procs: vec![
                ProcTicks { pid: 100, ticks: 580, start_ticks: 1000 },
                ProcTicks { pid: 101, ticks: 220, start_ticks: 1010 },
                ProcTicks { pid: 102, ticks: 40, start_ticks: 10050 },
            ],
            total_pss_kib: Some(600_000),
            process_count: 3,
        };
        let cpu = tree_cpu_percent(&prev, &curr, 100).unwrap();
        assert!((cpu - 70.0).abs() < 1e-6);
        assert!((tree_memory_mb(&curr).unwrap() - 614.4).abs() < 1e-6);
    }

    #[test]
    fn verify_stream_metric_checks_resolution_and_codec() {
        let avc_1080 = CodecMetric {
            seq: 10,
            codec: "c2.qti.avc.decoder".into(),
            mime: "video/avc".into(),
            width: 1920,
            height: 1080,
            playback_duration_s: 20,
            input_frames: 600,
        };
        assert_eq!(
            verify_stream_metric(Some(&avc_1080), Load::Daily, CodecExpectation::Avc, false).unwrap(),
            Some("H.264（AVC）".into())
        );
        assert!(
            verify_stream_metric(Some(&avc_1080), Load::FourK, CodecExpectation::Avc, false).is_err()
        );
        assert!(
            verify_stream_metric(Some(&avc_1080), Load::Daily, CodecExpectation::Av1, false).is_err()
        );
        assert_eq!(
            verify_stream_metric(Some(&avc_1080), Load::Daily, CodecExpectation::Auto, false).unwrap(),
            Some("H.264（AVC）".into())
        );
        assert!(verify_stream_metric(None, Load::Daily, CodecExpectation::Avc, false).is_err());
        assert_eq!(
            verify_stream_metric(None, Load::Daily, CodecExpectation::Avc, true).unwrap(),
            None
        );
    }

    #[test]
    fn validates_android_targets_and_package_overrides() {
        assert_eq!(
            validate_targets(&[TargetName::Giligili, TargetName::Bilibili, TargetName::Giligili])
                .unwrap(),
            vec![TargetName::Giligili, TargetName::Bilibili]
        );
        assert!(validate_targets(&[TargetName::Chrome]).is_err());
        assert!(app_override("giligili=app.apk").is_ok());
        assert!(app_override("bilibili=bili.apk").is_ok());
        assert!(app_override("chrome=c.apk").is_err());
    }
}
