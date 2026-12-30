use super::{
    ACTIVITY, Device, PACKAGE, Target, parse_bitmap_memory, parse_display_size, parse_gpu_image_bytes,
    parse_memory,
};
use crate::{
    core::{git_commit, metrics::median, positive, process},
    report::android::{
        FlowConditions, FlowMetrics as CoreMetrics, FlowReport, FlowRound as RoundSummary,
        MemorySnapshot, read_flow_report, render_flow_comparison, render_flow_single_markdown,
    },
};
use anyhow::{Context, Result, bail, ensure};
use chrono::Local;
use clap::Args;
use regex::Regex;
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::LazyLock,
    time::Instant,
};

#[derive(Args)]
pub struct Options {
    #[command(flatten)]
    target: Target,
    #[arg(
        long,
        default_value_t = 3,
        value_parser = clap::value_parser!(u32).range(2..=20),
        help = "多轮页面流转轮数（至少 2 轮）"
    )]
    rounds: u32,
    #[arg(
        long,
        default_value_t = 4,
        value_parser = clap::value_parser!(u32).range(1..=20),
        help = "每轮每个信息流频道的快速滑动次数"
    )]
    swipes_per_tab: u32,
    #[arg(
        long,
        default_value_t = 3.0,
        value_parser = positive,
        help = "全屏播放稳定等待时长（秒）"
    )]
    fullscreen_settle: f64,
    #[arg(
        long,
        default_value_t = 3.0,
        value_parser = positive,
        help = "退后台稳定等待时长（秒）"
    )]
    background_settle: f64,
    #[arg(long, help = "自定义版本标签（默认自动读取设备安装包版本与提交）")]
    label: Option<String>,
    #[arg(
        long,
        value_name = "FILE",
        help = "基线 JSON 报告路径，运行结束后直接输出对比表格"
    )]
    compare: Option<PathBuf>,
    #[arg(long, value_name = "FILE", help = "保存完整 JSON 报告（- 表示写入标准输出）")]
    out: Option<PathBuf>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Rect {
    x1: u32,
    y1: u32,
    x2: u32,
    y2: u32,
    clickable: bool,
}

impl Rect {
    fn center(self) -> (u32, u32) {
        ((self.x1 + self.x2) / 2, (self.y1 + self.y2) / 2)
    }

    fn height(self) -> u32 {
        self.y2.saturating_sub(self.y1)
    }
}

fn kib_to_mb(kib: u64) -> f64 {
    round2(kib as f64 * 1024.0 / 1_000_000.0)
}

fn bytes_to_mb(bytes: u64) -> f64 {
    round2(bytes as f64 / 1_000_000.0)
}

fn round2(value: f64) -> f64 {
    (value * 100.0).round_ties_even() / 100.0
}

fn focused(raw: &str) -> bool {
    raw.lines().any(|line| {
        line.trim()
            .strip_prefix("mCurrentFocus=Window{")
            .and_then(|s| s.strip_suffix('}'))
            .filter(|s| !s.contains(['{', '}']))
            .and_then(|s| s.rsplit_once(char::is_whitespace))
            .is_some_and(|(_, activity)| activity == ACTIVITY)
    })
}

fn parse_controls(raw: &str) -> Result<HashMap<String, Rect>> {
    static RECT_RE: LazyLock<Option<Regex>> =
        LazyLock::new(|| Regex::new(r"^\[([0-9]+),([0-9]+)\]\[([0-9]+),([0-9]+)\]$").ok());
    let rect_re = RECT_RE.as_ref().context("invalid_rect_regex")?;
    let (_, tree) = raw.split_once("<hierarchy").context("ui_missing")?;
    let (tree, _) = tree.split_once("</hierarchy>").context("ui_missing")?;
    let xml = format!("<hierarchy{tree}</hierarchy>");
    let doc = roxmltree::Document::parse(&xml).map_err(|_| anyhow::anyhow!("ui_unreadable"))?;
    let mut result: HashMap<String, Rect> = HashMap::new();
    for node in doc.descendants().filter(|n| n.has_tag_name("node")) {
        if node.attribute("package") != Some(PACKAGE) || node.attribute("enabled") != Some("true") {
            continue;
        }
        let id = node.attribute("resource-id").unwrap_or_default();
        if id.is_empty() {
            continue;
        }
        let Some(bounds) = node.attribute("bounds").and_then(|s| rect_re.captures(s)) else {
            continue;
        };
        let [x1, y1, x2, y2] = bounds.extract().1.map(|n| n.parse::<u32>().unwrap_or(u32::MAX));
        if x1 >= x2 || y1 >= y2 || x2 > 16384 || y2 > 16384 {
            continue;
        }
        let rect = Rect {
            x1,
            y1,
            x2,
            y2,
            clickable: node.attribute("clickable") == Some("true"),
        };
        result
            .entry(id.to_owned())
            .and_modify(|existing| {
                if !existing.clickable && rect.clickable {
                    *existing = rect;
                }
            })
            .or_insert(rect);
    }
    Ok(result)
}

fn compute_effective_mb(
    pss_mb: f64,
    graphics_pss_mb: Option<f64>,
    bitmap_nonmalloced_mb: Option<f64>,
    gpu_image_mb: Option<f64>,
) -> f64 {
    if graphics_pss_mb == Some(0.0) {
        round2(pss_mb + bitmap_nonmalloced_mb.unwrap_or(0.0) + gpu_image_mb.unwrap_or(0.0))
    } else {
        pss_mb
    }
}

fn parse_snapshot(meminfo: &str, gfxinfo: Option<&str>) -> Result<MemorySnapshot> {
    let mem = parse_memory(meminfo);
    let bitmaps = parse_bitmap_memory(meminfo);
    let pss_kib = mem["pss_kib"].as_u64().context("缺少 TOTAL PSS 内存读数")?;
    let pss_mb = kib_to_mb(pss_kib);
    let graphics_pss_mb = mem["graphics_pss_kib"].as_u64().map(kib_to_mb);
    let bitmap_nonmalloced_mb = bitmaps["nonmalloced_kib"].as_u64().map(kib_to_mb);
    let gpu_image_mb = gfxinfo.and_then(parse_gpu_image_bytes).map(bytes_to_mb);
    let effective_mb =
        compute_effective_mb(pss_mb, graphics_pss_mb, bitmap_nonmalloced_mb, gpu_image_mb);
    Ok(MemorySnapshot {
        pss_mb,
        effective_mb,
        rss_mb: mem["rss_kib"].as_u64().map(kib_to_mb),
        native_heap_mb: mem["native_heap_pss_kib"].as_u64().map(kib_to_mb),
        java_heap_mb: mem["java_heap_pss_kib"].as_u64().map(kib_to_mb),
        graphics_pss_mb,
        bitmap_malloced_mb: bitmaps["malloced_kib"].as_u64().map(kib_to_mb),
        bitmap_nonmalloced_mb,
        bitmap_total_mb: bitmaps["total_kib"].as_u64().map(kib_to_mb),
        bitmap_count: bitmaps["total_count"].as_u64(),
        gpu_image_mb,
        views: mem["views"].as_u64(),
    })
}

fn image_memory_mb(snapshot: &MemorySnapshot) -> f64 {
    snapshot.bitmap_total_mb.or(snapshot.gpu_image_mb).unwrap_or(0.0)
}

fn summarize_core_metrics(rounds: &[RoundSummary]) -> Result<CoreMetrics> {
    ensure!(rounds.len() >= 2, "至少需要 2 轮页面流转数据才能计算多轮净增量");
    let scroll_peak_mb = rounds
        .iter()
        .map(|r| r.scroll_peak_mb)
        .reduce(f64::max)
        .context("缺少刷屏峰值内存")?;
    let fullscreen_image_mb =
        median(rounds.iter().map(|r| r.fullscreen_image_mb)).context("缺少全屏图片内存")?;
    let fullscreen_resident_mb =
        median(rounds.iter().map(|r| r.fullscreen_resident_mb)).context("缺少全屏常驻内存")?;
    let background_mb = median(rounds.iter().map(|r| r.background_mb)).context("缺少退后台内存")?;
    let first_bg = rounds.first().context("缺少首轮退后台样本")?.background_mb;
    let last_bg = rounds.last().context("缺少末轮退后台样本")?.background_mb;
    Ok(CoreMetrics {
        scroll_peak_mb: round2(scroll_peak_mb),
        fullscreen_image_mb: round2(fullscreen_image_mb),
        fullscreen_resident_mb: round2(fullscreen_resident_mb),
        background_mb: round2(background_mb),
        multi_round_net_growth_mb: round2(last_bg - first_bg),
    })
}

fn select_video_card(
    controls: &HashMap<String, Rect>,
    screen_h: u32,
    round: u32,
) -> Option<(String, Rect)> {
    let min_y = screen_h * 14 / 100;
    let max_y = screen_h * 86 / 100;
    let mut cards: Vec<(u32, String, Rect)> = controls
        .iter()
        .filter_map(|(id, rect)| {
            let index = id.strip_prefix("video-card-")?.parse::<u32>().ok()?;
            let (_, cy) = rect.center();
            (cy >= min_y && cy <= max_y && rect.height() >= 80).then(|| (index, id.clone(), *rect))
        })
        .collect();
    cards.sort_by_key(|(index, _, _)| *index);
    if cards.is_empty() {
        return None;
    }
    let pick = ((round.saturating_sub(1)) as usize) % cards.len();
    let (_, id, rect) = cards.swap_remove(pick);
    Some((id, rect))
}

struct Runner {
    device: Device,
    pid: u32,
    width: u32,
    height: u32,
    label: String,
}

impl Runner {
    fn guard_process(&self) -> Result<()> {
        self.device.verify()?;
        ensure!(self.device.pid() == Some(self.pid), "测试期间应用进程已重启或退出");
        Ok(())
    }

    fn guard_foreground(&self) -> Result<()> {
        self.guard_process()?;
        let focus = self
            .device
            .capture(&["shell", "dumpsys window | grep -F mCurrentFocus="])?;
        ensure!(focused(&focus), "测试期间前台窗口已切换");
        Ok(())
    }

    fn key(&self, code: &str) -> Result<()> {
        self.guard_process()?;
        self.device.capture(&["shell", "input", "keyevent", code])?;
        Ok(())
    }

    fn tap(&self, x: u32, y: u32) -> Result<()> {
        self.guard_foreground()?;
        self.device
            .capture(&["shell", "input", "tap", &x.to_string(), &y.to_string()])?;
        Ok(())
    }

    fn swipe(&self, x1: u32, y1: u32, x2: u32, y2: u32, ms: u32) -> Result<()> {
        self.guard_foreground()?;
        self.device.capture(&[
            "shell",
            "input",
            "swipe",
            &x1.to_string(),
            &y1.to_string(),
            &x2.to_string(),
            &y2.to_string(),
            &ms.to_string(),
        ])?;
        Ok(())
    }

    fn dump_controls(&self) -> Result<HashMap<String, Rect>> {
        self.guard_foreground()?;
        let raw = self.device.capture(&["exec-out", "uiautomator", "dump", "/dev/tty"])?;
        parse_controls(&raw)
    }

    fn wait_controls(
        &self,
        timeout_s: f64,
        predicate: impl Fn(&HashMap<String, Rect>) -> bool,
    ) -> Result<HashMap<String, Rect>> {
        let start = Instant::now();
        while start.elapsed().as_secs_f64() < timeout_s {
            if let Ok(nodes) = self.dump_controls()
                && predicate(&nodes)
            {
                return Ok(nodes);
            }
            process::sleep(0.4)?;
        }
        bail!("等待目标界面控件超时")
    }

    fn snapshot(&self, include_gfx: bool) -> Result<MemorySnapshot> {
        self.guard_process()?;
        let mem = self.device.read(&["shell", "dumpsys", "meminfo", PACKAGE]);
        let gfx = include_gfx.then(|| {
            self.device
                .read(&["shell", "dumpsys", "gfxinfo", PACKAGE, "framestats"])
        });
        parse_snapshot(&mem, gfx.as_deref())
    }

    fn fast_scroll(&self, count: u32, samples: &mut Vec<MemorySnapshot>) -> Result<()> {
        let x = self.width / 2;
        let y_from = self.height * 76 / 100;
        let y_to = self.height * 24 / 100;
        for step in 1..=count {
            self.swipe(x, y_from, x, y_to, 200)?;
            process::sleep(0.35)?;
            if step % 2 == 0 || step == count {
                samples.push(self.snapshot(true)?);
            }
        }
        Ok(())
    }

    fn fullscreen_visible(nodes: &HashMap<String, Rect>) -> bool {
        nodes.contains_key("player-exit-fullscreen")
            || nodes.contains_key("tv-fullscreen-bottom-bar")
            || nodes.contains_key("player-collapse")
    }

    fn ensure_home_feed(&self) -> Result<HashMap<String, Rect>> {
        for _ in 0..4 {
            if let Ok(nodes) = self.dump_controls() {
                let has_card = nodes.keys().any(|k| k.starts_with("video-card-"));
                if has_card && !nodes.contains_key("detail") && !Self::fullscreen_visible(&nodes) {
                    return Ok(nodes);
                }
                if nodes.contains_key("detail") || Self::fullscreen_visible(&nodes) {
                    let _ = self.key("127");
                    process::sleep(0.25)?;
                    self.key("4")?;
                    process::sleep(0.9)?;
                    continue;
                }
                if let Some(home) = nodes.get("rail-home") {
                    let (x, y) = home.center();
                    self.tap(x, y)?;
                    process::sleep(0.9)?;
                    continue;
                }
            } else {
                let _ = self.key("127");
                process::sleep(0.25)?;
                let _ = self.key("4");
                process::sleep(0.9)?;
            }
        }
        self.wait_controls(15.0, |nodes| {
            nodes.keys().any(|k| k.starts_with("video-card-")) && !nodes.contains_key("detail")
        })
    }

    fn enter_fullscreen(&self) -> Result<()> {
        for attempt in 0..4 {
            let _ = self.key("127");
            process::sleep(0.35)?;
            if let Ok(nodes) = self.dump_controls() {
                if Self::fullscreen_visible(&nodes) {
                    return Ok(());
                }
                if let Some(button) =
                    nodes.get("player-fullscreen").or_else(|| nodes.get("more-enter-full"))
                {
                    let (x, y) = button.center();
                    self.tap(x, y)?;
                    self.wait_controls(5.0, Self::fullscreen_visible)?;
                    return Ok(());
                }
                if let Some(more) = nodes.get("player-more") {
                    let (x, y) = more.center();
                    self.tap(x, y)?;
                    process::sleep(0.4)?;
                    continue;
                }
                if let Some(player) = nodes.get("player").or_else(|| nodes.get("detail-player-surface"))
                {
                    let (x, y) = player.center();
                    self.tap(x, y)?;
                    process::sleep(0.45)?;
                    continue;
                }
            }
            if attempt < 3 {
                self.tap(self.width / 2, self.height * 18 / 100)?;
                process::sleep(0.45)?;
            }
        }
        bail!("未能在详情页进入全屏")
    }

    fn run_round(&self, round: u32, options: &Options) -> Result<RoundSummary> {
        let mut nodes = self.ensure_home_feed()?;
        let mut scroll_samples = Vec::new();

        let primary_tab = if round % 2 == 1 {
            "home-tab-0"
        } else {
            "home-tab-1"
        };
        let secondary_tab = match round % 3 {
            1 => "home-tab-1",
            2 => "home-tab-5",
            _ => "home-tab-0",
        };

        if let Some(tab) = nodes.get(primary_tab) {
            let (x, y) = tab.center();
            self.tap(x, y)?;
            process::sleep(0.9)?;
        }
        self.fast_scroll(options.swipes_per_tab, &mut scroll_samples)?;

        nodes = self.dump_controls()?;
        if let Some(tab) = nodes.get(secondary_tab).or_else(|| nodes.get("home-tab-1")) {
            let (x, y) = tab.center();
            self.tap(x, y)?;
            process::sleep(0.9)?;
        }
        self.fast_scroll(options.swipes_per_tab, &mut scroll_samples)?;

        process::sleep(0.4)?;
        let feed_nodes =
            self.wait_controls(10.0, |n| select_video_card(n, self.height, round).is_some())?;
        let (_, card_rect) =
            select_video_card(&feed_nodes, self.height, round).context("未找到可点击的视频卡片")?;
        let (cx, cy) = card_rect.center();
        self.tap(cx, cy)?;
        process::sleep(1.8)?;

        self.swipe(
            self.width / 2,
            self.height * 84 / 100,
            self.width / 2,
            self.height * 46 / 100,
            240,
        )?;
        process::sleep(0.8)?;

        self.enter_fullscreen()?;
        self.key("126")?;
        process::sleep(options.fullscreen_settle)?;

        let mut fullscreen_samples = Vec::new();
        for i in 0..3 {
            if i > 0 {
                process::sleep(0.8)?;
            }
            fullscreen_samples.push(self.snapshot(true)?);
        }

        let _ = self.key("127");
        process::sleep(0.3)?;
        self.key("4")?;
        process::sleep(0.8)?;
        self.key("4")?;
        process::sleep(1.0)?;

        let back_nodes = self.ensure_home_feed()?;
        let mine_id = if matches!(self.label.as_str(), "GiliGiliTablet" | "GiliGiliTV") {
            "rail-account"
        } else {
            "nav-mine"
        };
        if let Some(mine) = back_nodes.get(mine_id).or_else(|| back_nodes.get("nav-mine")) {
            let (x, y) = mine.center();
            self.tap(x, y)?;
            process::sleep(0.8)?;
            if let Ok(mine_nodes) = self.dump_controls()
                && let Some(home) = mine_nodes.get("rail-home")
            {
                let (hx, hy) = home.center();
                self.tap(hx, hy)?;
                process::sleep(1.2)?;
            }
        }
        let return_home = self.snapshot(true)?;

        self.key("3")?;
        process::sleep(options.background_settle)?;
        self.guard_process()?;
        let _ = self.snapshot(false)?;
        process::sleep(1.0)?;

        let mut background_samples = Vec::new();
        for i in 0..2 {
            if i > 0 {
                process::sleep(0.8)?;
            }
            background_samples.push(self.snapshot(true)?);
        }

        if round < options.rounds {
            self.device.start(false)?;
            process::sleep(1.2)?;
            self.guard_foreground()?;
        }

        let scroll_peak_mb = scroll_samples
            .iter()
            .map(|s| s.effective_mb)
            .reduce(f64::max)
            .context("缺少刷屏采样")?;
        let fullscreen_image_mb =
            median(fullscreen_samples.iter().map(image_memory_mb)).context("缺少全屏图片内存采样")?;
        let fullscreen_resident_mb =
            median(fullscreen_samples.iter().map(|s| s.effective_mb)).context("缺少全屏常驻内存采样")?;
        let background_mb =
            median(background_samples.iter().map(|s| s.effective_mb)).context("缺少退后台内存采样")?;

        Ok(RoundSummary {
            round,
            scroll_peak_mb: round2(scroll_peak_mb),
            fullscreen_image_mb: round2(fullscreen_image_mb),
            fullscreen_resident_mb: round2(fullscreen_resident_mb),
            return_home_mb: return_home.effective_mb,
            background_mb: round2(background_mb),
            scroll_samples,
            fullscreen_samples,
            return_home,
            background_samples,
        })
    }
}

fn save_json(path: &Path, report: &FlowReport) -> Result<()> {
    if path == Path::new("-") {
        serde_json::to_writer_pretty(std::io::stdout().lock(), report)?;
        println!();
        return Ok(());
    }
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    let text = serde_json::to_string_pretty(report)?;
    fs::write(path, format!("{text}\n")).with_context(|| format!("写入 {}", path.display()))
}

pub fn run(options: Options) -> Result<()> {
    let device = Device::new(&options.target)?;
    let device_label = device.verify()?;
    let sdk = device
        .read(&["shell", "getprop", "ro.build.version.sdk"])
        .trim()
        .parse::<u32>()
        .ok();
    let (width, height) =
        parse_display_size(&device.read(&["shell", "wm", "size"])).unwrap_or((1080, 2400));
    let version = device
        .read(&["shell", "dumpsys", "package", PACKAGE])
        .lines()
        .find_map(|line| {
            let trimmed = line.trim();
            trimmed
                .strip_prefix("versionName=")
                .map(|v| v.split_whitespace().next().unwrap_or(v).to_owned())
        });

    device.stop()?;
    device.verify()?;
    device.capture(&["shell", "input", "keyevent", "224"])?;
    device.start(false)?;
    let pid = device.pid().context("应用启动后未找到进程 PID")?;

    let runner = Runner {
        device,
        pid,
        width,
        height,
        label: device_label.clone(),
    };

    runner.wait_controls(20.0, |nodes| nodes.keys().any(|k| k.starts_with("video-card-")))?;
    process::sleep(1.0)?;

    let mut rounds = Vec::with_capacity(options.rounds as usize);
    for r in 1..=options.rounds {
        eprintln!("flow · 第 {r}/{} 轮", options.rounds);
        rounds.push(runner.run_round(r, &options)?);
    }

    let metrics = summarize_core_metrics(&rounds)?;
    let commit = git_commit().unwrap_or_else(|_| "unknown".into());
    let label = options
        .label
        .clone()
        .or_else(|| version.clone())
        .unwrap_or_else(|| commit.chars().take(8).collect());
    let uncounted_graphics = rounds
        .iter()
        .flat_map(|r| r.fullscreen_samples.iter())
        .all(|s| s.graphics_pss_mb == Some(0.0));
    let memory_metric = if uncounted_graphics {
        "pss_plus_uncounted_graphics_mb"
    } else {
        "pss_mb"
    };
    let report = FlowReport {
        schema: 1,
        label,
        version,
        commit,
        time: Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
        conditions: FlowConditions {
            device: device_label,
            sdk,
            display: [width, height],
            rounds: options.rounds,
            swipes_per_tab: options.swipes_per_tab,
            fullscreen_settle_s: options.fullscreen_settle,
            background_settle_s: options.background_settle,
            memory_metric: memory_metric.into(),
            image_metric: "native_allocations_bitmap_mb".into(),
        },
        metrics,
        rounds,
    };

    if let Some(out) = options.out.as_deref() {
        save_json(out, &report)?;
    }

    if options.out.as_deref() != Some(Path::new("-")) {
        if let Some(base_path) = options.compare.as_deref() {
            let baseline = read_flow_report(base_path)?;
            let table = render_flow_comparison(&baseline, &report, false)?;
            print!("{table}");
        } else {
            print!("{}", render_flow_single_markdown(&report));
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_snapshot(pss_mb: f64, bitmap_total_mb: f64) -> MemorySnapshot {
        MemorySnapshot {
            pss_mb,
            effective_mb: pss_mb,
            rss_mb: Some(pss_mb + 120.0),
            native_heap_mb: Some(50.0),
            java_heap_mb: Some(15.0),
            graphics_pss_mb: Some(80.0),
            bitmap_malloced_mb: Some(0.1),
            bitmap_nonmalloced_mb: Some(bitmap_total_mb - 0.1),
            bitmap_total_mb: Some(bitmap_total_mb),
            bitmap_count: Some(12),
            gpu_image_mb: Some(0.05),
            views: Some(180),
        }
    }

    #[test]
    fn parses_bitmap_gpu_image_and_display_size() {
        let mem = "\
            TOTAL PSS:   203471            TOTAL RSS:   335644\n\
            Native Heap:    51968                          55660\n\
            Java Heap:      16008                          46888\n\
            Graphics:       85428                          85432\n\
            Native Allocations\n\
               Bitmap (malloced):        2                             120\n\
            Bitmap (nonmalloced):       21                          11,348\n";
        let gfx = "\
            GPU Caches:\n\
              Other:\n\
                StencilAttachment: 256.00 KB (4 entries)\n\
              Image:\n\
                Texture: 8.50 MB (21 entries)\n\
              Scratch:\n\
                Texture: 4.00 MB (2 entries)\n\
            Total GPU memory usage:\n\
              12460748 bytes, 11.88 MB\n";
        let snap = parse_snapshot(mem, Some(gfx)).unwrap();
        assert_eq!(snap.pss_mb, kib_to_mb(203_471));
        assert_eq!(snap.effective_mb, kib_to_mb(203_471));
        assert_eq!(compute_effective_mb(160.0, Some(0.0), Some(74.5), Some(0.6)), 235.1);
        assert_eq!(compute_effective_mb(160.0, Some(85.0), Some(74.5), Some(0.6)), 160.0);
        assert_eq!(snap.bitmap_total_mb, Some(kib_to_mb(11_468)));
        assert_eq!(snap.bitmap_count, Some(23));
        assert_eq!(snap.gpu_image_mb, Some(bytes_to_mb((8.5 * 1024.0 * 1024.0) as u64)));
        assert_eq!(
            parse_display_size("Physical size: 1080x2400\nOverride size: 1264x2780\n"),
            Some((1264, 2780))
        );
    }

    #[test]
    fn aggregates_five_core_metrics_and_renders_comparison() -> Result<()> {
        let make_round = |round, peak, fs_img, fs_res, bg| RoundSummary {
            round,
            scroll_peak_mb: peak,
            fullscreen_image_mb: fs_img,
            fullscreen_resident_mb: fs_res,
            return_home_mb: bg + 4.0,
            background_mb: bg,
            scroll_samples: vec![sample_snapshot(peak, fs_img)],
            fullscreen_samples: vec![sample_snapshot(fs_res, fs_img)],
            return_home: sample_snapshot(bg + 4.0, fs_img),
            background_samples: vec![sample_snapshot(bg, fs_img)],
        };
        let base_rounds = vec![
            make_round(1, 320.0, 24.0, 295.0, 260.0),
            make_round(2, 345.0, 26.0, 305.0, 272.0),
            make_round(3, 355.0, 25.0, 310.0, 284.0),
        ];
        let cand_rounds = vec![
            make_round(1, 270.0, 4.2, 252.0, 226.0),
            make_round(2, 282.0, 4.1, 255.0, 229.0),
            make_round(3, 280.0, 4.3, 254.0, 231.0),
        ];
        let base_metrics = summarize_core_metrics(&base_rounds)?;
        let cand_metrics = summarize_core_metrics(&cand_rounds)?;
        assert_eq!(
            base_metrics,
            CoreMetrics {
                scroll_peak_mb: 355.0,
                fullscreen_image_mb: 25.0,
                fullscreen_resident_mb: 305.0,
                background_mb: 272.0,
                multi_round_net_growth_mb: 24.0,
            }
        );
        assert_eq!(
            cand_metrics,
            CoreMetrics {
                scroll_peak_mb: 282.0,
                fullscreen_image_mb: 4.2,
                fullscreen_resident_mb: 254.0,
                background_mb: 229.0,
                multi_round_net_growth_mb: 5.0,
            }
        );

        let conditions = FlowConditions {
            device: "GiliGiliPhone".into(),
            sdk: Some(36),
            display: [1080, 2400],
            rounds: 3,
            swipes_per_tab: 4,
            fullscreen_settle_s: 3.0,
            background_settle_s: 3.0,
            memory_metric: "pss_mb".into(),
            image_metric: "native_allocations_bitmap_mb".into(),
        };
        let report = |label: &str, metrics, rounds| FlowReport {
            schema: 1,
            label: label.into(),
            version: Some(label.into()),
            commit: "abc12345".into(),
            time: "2026-12-28 14:00:00".into(),
            conditions: conditions.clone(),
            metrics,
            rounds,
        };
        let table = render_flow_comparison(
            &report("v0.1.25", base_metrics, base_rounds),
            &report("current", cand_metrics, cand_rounds),
            false,
        )?;
        assert!(table.contains("| 刷屏峰值内存（MB） | 355.00 | 282.00 | -73.00 MB (-20.6%) |"));
        assert!(table.contains("| 全屏图片内存（MB） | 25.00 | 4.20 | -20.80 MB (-83.2%) |"));
        assert!(table.contains("| 全屏常驻内存（MB） | 305.00 | 254.00 | -51.00 MB (-16.7%) |"));
        assert!(table.contains("| 退后台内存（MB） | 272.00 | 229.00 | -43.00 MB (-15.8%) |"));
        assert!(table.contains("| 多轮净增量（MB） | +24.00 | +5.00 | -19.00 MB |"));
        Ok(())
    }

    #[test]
    fn selects_visible_video_cards_inside_safe_viewport() {
        let mut nodes = HashMap::new();
        nodes.insert(
            "video-card-0".into(),
            Rect {
                x1: 20,
                y1: 100,
                x2: 1060,
                y2: 200,
                clickable: true,
            },
        );
        nodes.insert(
            "video-card-1".into(),
            Rect { x1: 20, y1: 500, x2: 520, y2: 960, clickable: true },
        );
        nodes.insert(
            "video-card-2".into(),
            Rect {
                x1: 560,
                y1: 500,
                x2: 1060,
                y2: 960,
                clickable: true,
            },
        );
        assert_eq!(select_video_card(&nodes, 2400, 1).unwrap().0, "video-card-1");
        assert_eq!(select_video_card(&nodes, 2400, 2).unwrap().0, "video-card-2");
    }
}
