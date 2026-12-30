use super::showcase::{
    ANDROID_CLIENTS, Benchmark, Client, DESKTOP_CLIENTS, HOME_SETTLE_SECS, PlaybackTiming, ScrollUsage,
    Usage,
};
use crate::core::{TargetName, metrics::median};
use anyhow::{Context, Result, bail, ensure};
use std::{
    env,
    fmt::Write,
    fs,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('|', "&#124;")
        .replace(['\n', '\r'], " ")
}

fn middle(values: &[f64]) -> Result<f64> {
    median(values.iter().copied()).context("缺少启动耗时")
}

fn usage(samples: &[Usage]) -> Result<Usage> {
    Ok(Usage {
        memory_mb: median(samples.iter().map(|s| s.memory_mb)).context("缺少内存采样")?,
        cpu: median(samples.iter().map(|s| s.cpu)).context("缺少 CPU 采样")?,
    })
}

fn scroll_summary(samples: &[ScrollUsage]) -> Result<ScrollUsage> {
    Ok(ScrollUsage {
        cpu: median(samples.iter().map(|s| s.cpu)).context("缺少首页滑动 CPU 采样")?,
        memory_mb: median(samples.iter().map(|s| s.memory_mb)).context("缺少首页滑动内存采样")?,
        frame_p95_ms: median(samples.iter().map(|s| s.frame_p95_ms))
            .context("缺少首页滑动帧耗时采样")?,
        jank_percent: median(samples.iter().map(|s| s.jank_percent))
            .context("缺少首页滑动卡顿率采样")?,
    })
}

struct Summary<'a> {
    client: &'a Client,
    name: &'static str,
    color: &'static str,
    home: Usage,
    daily: Usage,
    four_k: Usage,
    cold: f64,
    tab: Option<f64>,
    scroll: Option<ScrollUsage>,
}

fn build_summaries<'a>(
    data: &'a Benchmark,
    order: &[(TargetName, &'static str, &'static str)],
) -> Result<Vec<Summary<'a>>> {
    let mut clients = Vec::with_capacity(order.len());
    for &(name, label, color) in order {
        let client = data
            .clients
            .iter()
            .find(|c| c.name == name)
            .with_context(|| format!("缺少 {name} 数据"))?;
        clients.push(Summary {
            client,
            name: label,
            color,
            home: usage(&client.home)?,
            daily: usage(&client.daily)?,
            four_k: usage(&client.four_k)?,
            cold: middle(&client.cold_s)?,
            tab: (!client.tab_s.is_empty()).then(|| middle(&client.tab_s)).transpose()?,
            scroll: client.scroll.as_deref().map(scroll_summary).transpose()?,
        });
    }
    Ok(clients)
}

fn timing_description(data: &Benchmark) -> (String, &'static str) {
    let home = PlaybackTiming { warmup: HOME_SETTLE_SECS, seconds: data.seconds };
    let timing = |c: &Client| c.playback_timing.unwrap_or(home);
    let first = timing(&data.clients[0]);
    let mixed = data.clients.iter().any(|c| timing(c) != first);
    let mut conditions = format!("首页每轮预热 {} 秒，采样 {} 秒。", home.warmup, home.seconds);
    let warning = if mixed {
        "各端播放计时不同，结果仅供参考。"
    } else {
        ""
    };
    if mixed {
        for c in &data.clients {
            let t = timing(c);
            let _ = write!(conditions, "{} 播放预热 {} 秒，采样 {} 秒。", c.name, t.warmup, t.seconds);
        }
    } else if first == home {
        conditions = format!("首页与播放场景每轮预热 {} 秒，采样 {} 秒。", home.warmup, home.seconds);
    } else {
        let _ = write!(conditions, "播放每轮预热 {} 秒，采样 {} 秒。", first.warmup, first.seconds);
    }
    (conditions, warning)
}

fn rounds_text(runs: usize) -> String {
    match runs {
        1 => "单轮实测".to_string(),
        3 => "各项取三轮中位数".to_string(),
        _ => format!("各项取 {runs} 轮中位数"),
    }
}

pub(super) fn desktop_report(data: &Benchmark) -> Result<(String, String)> {
    let clients = build_summaries(data, &DESKTOP_CLIENTS)?;
    let runs = clients[0].client.cold_s.len();
    let count = rounds_text(runs);
    let giligili = clients
        .iter()
        .find(|c| c.client.name == TargetName::Giligili)
        .context("缺少 GiliGili 数据")?;
    let version = format!(" · GiliGili {}", giligili.client.version);
    let environment = data.environment.strip_suffix(&version).unwrap_or(&data.environment);
    let env = format!("{}{} · {count}", escape(environment), escape(&version));
    let video = format!(
        "1080p 播放 {}，4K 播放 {}。四端统一使用 {}编码。",
        data.daily,
        data.four_k,
        escape(&data.codec)
    );
    let mut md = format!(
        "# Benchmark\n\n{} · {env}\n\n![Benchmark](screenshot/benchmark.png)\n\n## 测试结果\n\n| 指标 |",
        escape(&data.date)
    );
    for c in &clients {
        write!(md, " {} |", c.name)?;
    }
    md.push_str("\n|:--|--:|--:|--:|--:|\n| 版本 |");
    for c in &clients {
        write!(md, " {} |", escape(&c.client.version))?;
    }
    md.push('\n');
    let mut html = format!(
        "<!doctype html><meta charset=utf-8><style>{}</style><h1>Benchmark</h1><main>",
        include_str!("chart.css")
    );
    let mut panel =
        |title: &str, floor: f64, value: fn(&Summary) -> Option<f64>, startup: bool| -> Result<()> {
            let peak = clients
                .iter()
                .filter_map(value)
                .chain(clients.iter().filter_map(|c| c.tab.filter(|_| startup)))
                .fold(0., f64::max);
            let scale = peak.max(floor);
            let class = if startup { "startup" } else { "" };
            write!(md, "| {title} |")?;
            write!(html, "<section class='{class}'><h2>{title}</h2>")?;
            for c in &clients {
                let Some(v) = value(c) else {
                    md.push_str(" — |");
                    continue;
                };
                let tab = c.tab.filter(|_| startup);
                let label = match tab {
                    Some(t) => format!("{t:.3}/{v:.3}"),
                    None if startup => format!("{v:.3}"),
                    None => format!("{v:.2}"),
                };
                write!(md, " {label} |")?;
                let track = if tab.is_some() { "track paired" } else { "track" };
                write!(
                    html,
                    "<div class='row' style='--color:{}'><span>{}</span><div class='{track}'>",
                    c.color, c.name
                )?;
                for n in tab.into_iter().chain([v]) {
                    write!(html, "<i style='width:{:.4}%'></i>", n / scale * 100.)?;
                }
                write!(html, "</div><strong>{label}</strong></div>")?;
            }
            md.push('\n');
            html.push_str("</section>");
            Ok(())
        };
    let cpu = clients
        .iter()
        .flat_map(|c| [c.daily.cpu, c.four_k.cpu])
        .fold(90., f64::max);
    let mb = clients
        .iter()
        .flat_map(|c| [c.daily.memory_mb, c.four_k.memory_mb])
        .fold(1100., f64::max);
    panel("1080p 在线播放 · CPU（%）", cpu, |c| Some(c.daily.cpu), false)?;
    panel("1080p 在线播放 · 内存（MB）", mb, |c| Some(c.daily.memory_mb), false)?;
    panel("4K 在线播放 · CPU（%）", cpu, |c| Some(c.four_k.cpu), false)?;
    panel("4K 在线播放 · 内存（MB）", mb, |c| Some(c.four_k.memory_mb), false)?;
    panel("首页静置 · CPU（%）", 10., |c| Some(c.home.cpu), false)?;
    panel("首页静置 · 内存（MB）", 600., |c| Some(c.home.memory_mb), false)?;
    panel("启动耗时（s）", 1., |c| Some(c.cold), true)?;
    if clients.iter().any(|c| c.client.package_mb.is_some()) {
        panel("安装包（MB）", 200., |c| c.client.package_mb, false)?;
    }
    let verified = clients.iter().all(|c| c.client.danmaku_off_verified);
    if verified {
        html.push_str("<div class='playback-frame'><span>关闭弹幕</span></div>");
    }
    html.push_str("</main>");
    let mut dm_note = String::new();
    if let Some(dm) = &giligili.client.danmaku {
        let off = usage(&dm.off)?;
        let on = usage(&dm.on)?;
        let count = median(dm.counts.iter().map(|&n| n as f64)).context("缺少弹幕计数")?;
        html.push_str("<main class='danmaku'>");
        for (title, a, b, floor) in [
            ("CPU（%）", off.cpu, on.cpu, 60.),
            ("内存（MB）", off.memory_mb, on.memory_mb, 360.),
        ] {
            let scale = a.max(b).max(floor);
            write!(html, "<section><h2>{title}</h2>")?;
            for (label, color, value) in [("关闭弹幕", "#B3DEFF", a), ("开启弹幕", giligili.color, b)]
            {
                let width = value / scale * 100.;
                write!(
                    html,
                    "<div class='row' style='--color:{color}'><span>{label}</span><div class='track'><i style='width:{width:.4}%'></i></div><strong>{value:.2}</strong></div>"
                )?;
            }
            html.push_str("</section>");
        }
        write!(
            html,
            "<div class='playback-frame'><span>GiliGili · 1080p 高密度弹幕 · {} 秒 {count} 条</span></div></main>",
            dm.seconds
        )?;
        write!(
            dm_note,
            "<p><b>弹幕测试</b><span>{} · {}–{} 秒 · {}</span></p>",
            escape(&dm.video),
            dm.start_s,
            dm.start_s + dm.seconds,
            escape(&dm.conditions)
        )?;
    }
    let chrome = clients
        .iter()
        .find(|c| c.tab.is_some())
        .context("缺少 Chrome 启动耗时")?;
    let extensions = data
        .chrome_extensions
        .map_or_else(|| "扩展已禁用".into(), |n| format!("第三方扩展为 {n}"));
    let note = format!(
        "使用已登录的独立配置，{extensions}。新开标签页用时 {:.3} 秒，冷启动用时 {:.3} 秒。",
        chrome.tab.context("缺少新标签页耗时")?,
        chrome.cold
    );
    let (conditions, warning) = timing_description(data);
    write!(
        html,
        "<aside><p><b>测试环境</b><span>{env}</span></p><p><b>在线播放</b><span>{video}{warning}</span></p>{dm_note}<p><b>Chrome</b><span>{note}</span></p></aside>"
    )?;
    let danmaku = if verified { "四端均关闭弹幕。" } else { "" };
    writeln!(
        md,
        "\n## 测试条件\n\n- {video}{danmaku}\n- {conditions}{warning}CPU 以单核满载为 100%，内存统计进程树的物理占用。\n- Chrome {note}"
    )?;
    Ok((md, html))
}

pub(super) fn android_report(data: &Benchmark) -> Result<(String, String, u32)> {
    let clients = build_summaries(data, &ANDROID_CLIENTS)?;
    let runs = clients[0].client.cold_s.len();
    let count = rounds_text(runs);
    let giligili = clients
        .iter()
        .find(|c| c.client.name == TargetName::Giligili)
        .context("缺少 GiliGili 数据")?;
    let version = format!(" · GiliGili {}", giligili.client.version);
    let environment = data.environment.strip_suffix(&version).unwrap_or(&data.environment);
    let env = format!("{}{} · {count}", escape(environment), escape(&version));
    let video = format!(
        "1080p 播放 {}，4K 播放 {}。两端统一使用 {}编码。",
        data.daily,
        data.four_k,
        escape(&data.codec)
    );
    let mut md = format!(
        "# Android Benchmark\n\n{} · {env}\n\n![Android Benchmark](screenshot/benchmark.png)\n\n## 测试结果\n\n| 指标 |",
        escape(&data.date)
    );
    for c in &clients {
        write!(md, " {} |", c.name)?;
    }
    md.push_str("\n|:--|--:|--:|\n| 版本 |");
    for c in &clients {
        write!(md, " {} |", escape(&c.client.version))?;
    }
    md.push('\n');

    let mut html = format!(
        "<!doctype html><meta charset=utf-8><style>{}</style><h1>Android Benchmark</h1><main>",
        include_str!("chart.css")
    );

    let render_panel = |md: &mut String,
                        html: &mut String,
                        md_title: &str,
                        chart_title: &str,
                        floor: f64,
                        value: fn(&Summary) -> Option<f64>,
                        precision: usize|
     -> Result<()> {
        let peak = clients.iter().filter_map(value).fold(0., f64::max);
        let scale = peak.max(floor);
        write!(md, "| {md_title} |")?;
        write!(html, "<section><h2>{chart_title}</h2>")?;
        for c in &clients {
            let Some(v) = value(c) else {
                md.push_str(" — |");
                continue;
            };
            let label = format!("{v:.precision$}");
            write!(md, " {label} |")?;
            let width = if scale > 0.0 {
                (v / scale * 100.0).clamp(0.0, 100.0)
            } else {
                0.0
            };
            write!(
                html,
                "<div class='row' style='--color:{}'><span>{}</span><div class='track'><i style='width:{width:.4}%'></i></div><strong>{label}</strong></div>",
                c.color, c.name
            )?;
        }
        md.push('\n');
        html.push_str("</section>");
        Ok(())
    };

    let cpu = clients
        .iter()
        .flat_map(|c| [c.daily.cpu, c.four_k.cpu])
        .fold(80., f64::max);
    let mb = clients
        .iter()
        .flat_map(|c| [c.daily.memory_mb, c.four_k.memory_mb])
        .fold(1000., f64::max);
    render_panel(
        &mut md,
        &mut html,
        "1080p 在线播放 · CPU（%）",
        "1080p 在线播放 · CPU（%）",
        cpu,
        |c| Some(c.daily.cpu),
        2,
    )?;
    render_panel(
        &mut md,
        &mut html,
        "1080p 在线播放 · 内存（MB）",
        "1080p 在线播放 · 内存（MB）",
        mb,
        |c| Some(c.daily.memory_mb),
        2,
    )?;
    render_panel(
        &mut md,
        &mut html,
        "4K 在线播放 · CPU（%）",
        "4K 在线播放 · CPU（%）",
        cpu,
        |c| Some(c.four_k.cpu),
        2,
    )?;
    render_panel(
        &mut md,
        &mut html,
        "4K 在线播放 · 内存（MB）",
        "4K 在线播放 · 内存（MB）",
        mb,
        |c| Some(c.four_k.memory_mb),
        2,
    )?;
    render_panel(
        &mut md,
        &mut html,
        "首页静置 · CPU（%）",
        "首页静置 · CPU（%）",
        10.,
        |c| Some(c.home.cpu),
        2,
    )?;
    render_panel(
        &mut md,
        &mut html,
        "首页静置 · 内存（MB）",
        "首页静置 · 内存（MB）",
        600.,
        |c| Some(c.home.memory_mb),
        2,
    )?;
    render_panel(&mut md, &mut html, "启动耗时（s）", "启动耗时（s）", 1., |c| Some(c.cold), 3)?;
    if clients.iter().any(|c| c.client.package_mb.is_some()) {
        render_panel(
            &mut md,
            &mut html,
            "安装包（MB）",
            "安装包（MB）",
            200.,
            |c| c.client.package_mb,
            2,
        )?;
    }

    let verified = clients.iter().all(|c| c.client.danmaku_off_verified);
    if verified {
        html.push_str("<div class='playback-frame'><span>关闭弹幕</span></div>");
    }
    html.push_str("</main>");

    let has_scroll = clients.iter().all(|c| c.scroll.is_some());
    let mut scroll_note = String::new();
    if has_scroll {
        html.push_str("<main class='scroll'>");
        let scroll_cpu = clients
            .iter()
            .filter_map(|c| c.scroll.map(|s| s.cpu))
            .fold(80., f64::max);
        let scroll_mb = clients
            .iter()
            .filter_map(|c| c.scroll.map(|s| s.memory_mb))
            .fold(600., f64::max);
        render_panel(
            &mut md,
            &mut html,
            "首页滑动 · 帧耗时 P95（ms）",
            "帧耗时 P95（ms）",
            16.7,
            |c| c.scroll.map(|s| s.frame_p95_ms),
            2,
        )?;
        render_panel(
            &mut md,
            &mut html,
            "首页滑动 · 卡顿率（%）",
            "卡顿率（%）",
            5.0,
            |c| c.scroll.map(|s| s.jank_percent),
            2,
        )?;
        render_panel(
            &mut md,
            &mut html,
            "首页滑动 · CPU（%）",
            "CPU（%）",
            scroll_cpu,
            |c| c.scroll.map(|s| s.cpu),
            2,
        )?;
        render_panel(
            &mut md,
            &mut html,
            "首页滑动 · 内存（MB）",
            "内存（MB）",
            scroll_mb,
            |c| c.scroll.map(|s| s.memory_mb),
            2,
        )?;
        html.push_str("<div class='playback-frame'><span>首页滑动</span></div></main>");
        scroll_note.push_str("<p><b>首页滑动</b><span>两端执行相同首页连续滑动手势，统计帧耗时 P95、卡顿率、CPU 与全部进程 PSS 内存。</span></p>");
    }

    let (conditions, warning) = timing_description(data);
    let danmaku = if verified { "两端均关闭弹幕。" } else { "" };
    let stats_line = format!(
        "{conditions}{warning}CPU 以单核满载为 100%，内存统计应用全部进程 TOTAL PSS（十进制 MB）。"
    );
    write!(
        html,
        "<aside><p><b>测试环境</b><span>{env}</span></p><p><b>在线播放</b><span>{video}{danmaku}{warning}</span></p>{scroll_note}<p><b>统计口径</b><span>{stats_line}</span></p></aside>"
    )?;

    writeln!(md, "\n## 测试条件\n\n- {video}{danmaku}")?;
    writeln!(md, "- {stats_line}")?;
    if has_scroll {
        writeln!(
            md,
            "- 首页滑动在两端首页执行相同连续滑动手势，通过 `dumpsys gfxinfo framestats` 统计帧耗时 P95 与卡顿率。"
        )?;
    }
    let height = if has_scroll { 1075 } else { 735 };
    Ok((md, html, height))
}

fn find_chrome() -> Result<PathBuf> {
    if let Some(custom) = env::var_os("GILIGILI_BENCH_CHROME").filter(|v| !v.is_empty()) {
        let path = PathBuf::from(custom);
        ensure!(path.is_file(), "GILIGILI_BENCH_CHROME 指向的文件不存在：{}", path.display());
        return Ok(path);
    }
    #[cfg(target_os = "macos")]
    {
        Ok(TargetName::Chrome
            .resolve(&crate::platform::macos::Macos, None)?
            .executable)
    }
    #[cfg(not(target_os = "macos"))]
    {
        #[cfg(windows)]
        let candidates = [
            "chrome.exe",
            "msedge.exe",
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
            r"C:\Program Files (x86)\Google\Chrome\Application\chrome.exe",
            r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe",
        ];
        #[cfg(not(windows))]
        let candidates = [
            "google-chrome-stable",
            "google-chrome",
            "chromium",
            "chromium-browser",
            "/usr/bin/google-chrome-stable",
            "/usr/bin/google-chrome",
            "/usr/bin/chromium",
        ];
        for candidate in candidates {
            let path = PathBuf::from(candidate);
            if path.is_absolute() && path.is_file() {
                return Ok(path);
            }
            if let Some(paths) = env::var_os("PATH") {
                for dir in env::split_paths(&paths) {
                    let full = dir.join(candidate);
                    if full.is_file() {
                        return Ok(full);
                    }
                }
            }
        }
        bail!("未找到可用的 Chrome/Chromium 浏览器用于导出 PNG，可设置 GILIGILI_BENCH_CHROME 指定路径")
    }
}

fn run_chrome(mut cmd: Command, timeout: Duration) -> Result<std::process::Output> {
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().context("启动 Chrome 失败")?;
    let deadline = Instant::now() + timeout;
    loop {
        if child.try_wait()?.is_some() {
            return Ok(child.wait_with_output()?);
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            bail!("导出 PNG 超时（{}s）", timeout.as_secs());
        }
        thread::sleep(Duration::from_millis(25));
    }
}

pub(super) fn screenshot(dir: &Path, html: &str, height: u32) -> Result<()> {
    let chrome = find_chrome()?;
    let dir = dir.canonicalize()?;
    let page = dir.join("chart.html");
    let png = dir.join("benchmark.png");
    fs::write(&page, html)?;
    let url = url::Url::from_file_path(page).map_err(|_| anyhow::anyhow!("无效的图表路径"))?;
    let mut cmd = Command::new(chrome);
    cmd.args([
        "--headless",
        "--hide-scrollbars",
        "--no-first-run",
        "--disable-background-networking",
        "--disable-extensions",
        "--disable-sync",
        "--disable-gpu",
        "--force-device-scale-factor=2",
    ])
    .arg(format!("--window-size=1160,{height}"))
    .arg(format!("--user-data-dir={}", dir.join("profile").display()))
    .arg(format!("--screenshot={}", png.display()))
    .arg(url.as_str());
    let output = run_chrome(cmd, Duration::from_secs(30))?;
    let detail = String::from_utf8_lossy(&output.stderr);
    ensure!(
        output.status.success() && png.is_file(),
        "导出 PNG 失败（{}）：{}",
        output.status,
        detail.trim()
    );
    Ok(())
}
