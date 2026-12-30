use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{fmt::Write as _, fs, path::Path};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HomeScrollMetrics {
    pub cpu_percent: f64,
    pub frame_p95_ms: f64,
    pub jank_percent: f64,
    pub settle_image_ms: f64,
    pub peak_memory_mb: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FlingObservation {
    pub kind: String,
    pub frames: usize,
    pub settle_s: f64,
    pub ready_s: f64,
    pub settle_image_ms: f64,
    pub cover_area_ratio: f64,
    pub settle_ready_ratio: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HomeScrollRound {
    pub round: u32,
    pub metrics: HomeScrollMetrics,
    pub observed_frames: usize,
    pub classified_frames: u64,
    pub missed_frames: u64,
    pub disjoint_ring_windows: u64,
    pub scroll_duration_s: f64,
    pub memory_samples: usize,
    pub flings: Vec<FlingObservation>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HomeScrollReport {
    pub schema: u32,
    pub scene: String,
    pub fixture: String,
    pub version: String,
    pub commit: String,
    pub time: String,
    pub profile: String,
    pub conditions: Value,
    pub summary: HomeScrollMetrics,
    pub rounds: Vec<HomeScrollRound>,
}

pub fn read_home_scroll_report(path: &Path) -> Result<HomeScrollReport> {
    let bytes = fs::read(path).with_context(|| format!("读取 {}", path.display()))?;
    serde_json::from_slice(&bytes).with_context(|| format!("解析 {}", path.display()))
}

fn format_home_scroll_delta(base: f64, now: f64, pp: bool) -> String {
    let delta = now - base;
    if pp {
        return format!("{:+.2} pp", if delta.abs() < 0.005 { 0.0 } else { delta });
    }
    if base.abs() < 1e-6 {
        return format!("{:+.2}", if delta.abs() < 0.005 { 0.0 } else { delta });
    }
    let pct = delta / base * 100.0;
    format!(
        "{:+.2} ({:+.1}%)",
        if delta.abs() < 0.005 { 0.0 } else { delta },
        if pct.abs() < 0.05 { 0.0 } else { pct }
    )
}

pub fn render_home_scroll_comparison(
    baseline: &HomeScrollReport,
    candidate: &HomeScrollReport,
) -> String {
    let rows = [
        (
            "处理器占用",
            "%",
            baseline.summary.cpu_percent,
            candidate.summary.cpu_percent,
            false,
        ),
        (
            "帧耗时 P95",
            "ms",
            baseline.summary.frame_p95_ms,
            candidate.summary.frame_p95_ms,
            false,
        ),
        (
            "卡顿率",
            "%",
            baseline.summary.jank_percent,
            candidate.summary.jank_percent,
            true,
        ),
        (
            "停稳出图耗时",
            "ms",
            baseline.summary.settle_image_ms,
            candidate.summary.settle_image_ms,
            false,
        ),
        (
            "峰值内存",
            "MB",
            baseline.summary.peak_memory_mb,
            candidate.summary.peak_memory_mb,
            false,
        ),
    ];
    let mut out = String::new();
    out.push_str(&format!(
        "| 核心指标 | 单位 | 基线版本（{}） | 当前版本（{}） | 变化 |\n",
        baseline.version, candidate.version
    ));
    out.push_str("| --- | --- | ---: | ---: | ---: |\n");
    for (name, unit, old, now, pp) in rows {
        out.push_str(&format!(
            "| {name} | {unit} | {old:.2} | {now:.2} | {} |\n",
            format_home_scroll_delta(old, now, pp)
        ));
    }
    out
}

pub fn print_home_scroll_summary(report: &HomeScrollReport) {
    println!(
        "\n首页离线浏览与快速滚动 · {} · {} · {} 轮中位数",
        report.version,
        report.profile,
        report.rounds.len()
    );
    println!("| 核心指标 | 单位 | 中位数 |");
    println!("| --- | --- | ---: |");
    println!("| 处理器占用 | % | {:.2} |", report.summary.cpu_percent);
    println!("| 帧耗时 P95 | ms | {:.2} |", report.summary.frame_p95_ms);
    println!("| 卡顿率 | % | {:.2} |", report.summary.jank_percent);
    println!("| 停稳出图耗时 | ms | {:.2} |", report.summary.settle_image_ms);
    println!("| 峰值内存 | MB | {:.2} |", report.summary.peak_memory_mb);
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MemorySnapshot {
    pub pss_mb: f64,
    pub effective_mb: f64,
    pub rss_mb: Option<f64>,
    pub native_heap_mb: Option<f64>,
    pub java_heap_mb: Option<f64>,
    pub graphics_pss_mb: Option<f64>,
    pub bitmap_malloced_mb: Option<f64>,
    pub bitmap_nonmalloced_mb: Option<f64>,
    pub bitmap_total_mb: Option<f64>,
    pub bitmap_count: Option<u64>,
    pub gpu_image_mb: Option<f64>,
    pub views: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FlowRound {
    pub round: u32,
    pub scroll_peak_mb: f64,
    pub fullscreen_image_mb: f64,
    pub fullscreen_resident_mb: f64,
    pub return_home_mb: f64,
    pub background_mb: f64,
    pub scroll_samples: Vec<MemorySnapshot>,
    pub fullscreen_samples: Vec<MemorySnapshot>,
    pub return_home: MemorySnapshot,
    pub background_samples: Vec<MemorySnapshot>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct FlowMetrics {
    pub scroll_peak_mb: f64,
    pub fullscreen_image_mb: f64,
    pub fullscreen_resident_mb: f64,
    pub background_mb: f64,
    pub multi_round_net_growth_mb: f64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FlowConditions {
    pub device: String,
    pub sdk: Option<u32>,
    pub display: [u32; 2],
    pub rounds: u32,
    pub swipes_per_tab: u32,
    pub fullscreen_settle_s: f64,
    pub background_settle_s: f64,
    pub memory_metric: String,
    pub image_metric: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FlowReport {
    pub schema: u32,
    pub label: String,
    pub version: Option<String>,
    pub commit: String,
    pub time: String,
    pub conditions: FlowConditions,
    pub metrics: FlowMetrics,
    pub rounds: Vec<FlowRound>,
}

pub fn read_flow_report(path: &Path) -> Result<FlowReport> {
    let bytes = fs::read(path).with_context(|| format!("读取 {}", path.display()))?;
    serde_json::from_slice(&bytes).with_context(|| format!("解析 {}", path.display()))
}

fn escape_md(text: &str) -> String {
    text.replace('|', "&#124;").replace(['\n', '\r'], " ")
}

fn format_flow_delta(base: f64, cand: f64, relative: bool) -> String {
    let delta = cand - base;
    let clean = if delta.abs() < 0.005 { 0.0 } else { delta };
    if !relative || base.abs() < 0.01 {
        format!("{clean:+.2} MB")
    } else {
        let pct = delta / base * 100.0;
        let pct = if pct.abs() < 0.05 { 0.0 } else { pct };
        format!("{clean:+.2} MB ({pct:+.1}%)")
    }
}

pub fn render_flow_single_markdown(report: &FlowReport) -> String {
    let mut md = String::new();
    let _ = writeln!(
        md,
        "### 多轮页面流转内存结果 · {} ({} · {} 轮)\n",
        escape_md(&report.label),
        escape_md(&report.conditions.device),
        report.conditions.rounds
    );
    let _ = writeln!(md, "| 核心指标 | {} |", escape_md(&report.label));
    let _ = writeln!(md, "|:--|--:|");
    let _ = writeln!(md, "| 刷屏峰值内存（MB） | {:.2} |", report.metrics.scroll_peak_mb);
    let _ = writeln!(md, "| 全屏图片内存（MB） | {:.2} |", report.metrics.fullscreen_image_mb);
    let _ = writeln!(md, "| 全屏常驻内存（MB） | {:.2} |", report.metrics.fullscreen_resident_mb);
    let _ = writeln!(md, "| 退后台内存（MB） | {:.2} |", report.metrics.background_mb);
    let _ = writeln!(md, "| 多轮净增量（MB） | {:+.2} |", report.metrics.multi_round_net_growth_mb);
    md
}

pub fn render_flow_comparison(
    baseline: &FlowReport,
    candidate: &FlowReport,
    allow_diff: bool,
) -> Result<String> {
    if !allow_diff {
        ensure!(
            baseline.conditions.device == candidate.conditions.device
                && baseline.conditions.display == candidate.conditions.display,
            "测试设备不一致：基线 {} ({:?}) vs 候选 {} ({:?})；如需横向参考请传 --allow-env-diff",
            baseline.conditions.device,
            baseline.conditions.display,
            candidate.conditions.device,
            candidate.conditions.display
        );
        ensure!(
            baseline.conditions.rounds == candidate.conditions.rounds
                && baseline.conditions.swipes_per_tab == candidate.conditions.swipes_per_tab,
            "流转参数不一致：基线 {} 轮/{} 滑 vs 候选 {} 轮/{} 滑；如需横向参考请传 --allow-env-diff",
            baseline.conditions.rounds,
            baseline.conditions.swipes_per_tab,
            candidate.conditions.rounds,
            candidate.conditions.swipes_per_tab
        );
    }

    let base_name = escape_md(&baseline.label);
    let cand_name = escape_md(&candidate.label);
    let mut md = String::new();
    let _ = writeln!(md, "| 核心指标 | {base_name} | {cand_name} | 变化（相对基线） |");
    let _ = writeln!(md, "|:--|--:|--:|--:|");
    let rows = [
        (
            "刷屏峰值内存（MB）",
            baseline.metrics.scroll_peak_mb,
            candidate.metrics.scroll_peak_mb,
            true,
        ),
        (
            "全屏图片内存（MB）",
            baseline.metrics.fullscreen_image_mb,
            candidate.metrics.fullscreen_image_mb,
            true,
        ),
        (
            "全屏常驻内存（MB）",
            baseline.metrics.fullscreen_resident_mb,
            candidate.metrics.fullscreen_resident_mb,
            true,
        ),
        (
            "退后台内存（MB）",
            baseline.metrics.background_mb,
            candidate.metrics.background_mb,
            true,
        ),
        (
            "多轮净增量（MB）",
            baseline.metrics.multi_round_net_growth_mb,
            candidate.metrics.multi_round_net_growth_mb,
            false,
        ),
    ];
    for (name, b, c, relative) in rows {
        let b_str = if relative {
            format!("{b:.2}")
        } else {
            format!("{b:+.2}")
        };
        let c_str = if relative {
            format!("{c:.2}")
        } else {
            format!("{c:+.2}")
        };
        let delta = format_flow_delta(b, c, relative);
        let _ = writeln!(md, "| {name} | {b_str} | {c_str} | {delta} |");
    }
    Ok(md)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn comparison_table_renders_five_core_metrics() {
        let make = |version: &str, m: HomeScrollMetrics| HomeScrollReport {
            schema: 1,
            scene: "home-scroll".into(),
            fixture: "home-scroll-v1-n180".into(),
            version: version.into(),
            commit: "abc".into(),
            time: "2026-12-28-140000".into(),
            profile: "android-ace3-home-scroll".into(),
            conditions: json!({}),
            summary: m,
            rounds: Vec::new(),
        };
        let base = make(
            "0.1.25",
            HomeScrollMetrics {
                cpu_percent: 42.0,
                frame_p95_ms: 14.5,
                jank_percent: 6.2,
                settle_image_ms: 380.0,
                peak_memory_mb: 240.0,
            },
        );
        let cand = make(
            "current",
            HomeScrollMetrics {
                cpu_percent: 33.6,
                frame_p95_ms: 9.8,
                jank_percent: 2.1,
                settle_image_ms: 190.0,
                peak_memory_mb: 192.0,
            },
        );
        let table = render_home_scroll_comparison(&base, &cand);
        assert!(table.contains("处理器占用"));
        assert!(table.contains("帧耗时 P95"));
        assert!(table.contains("卡顿率"));
        assert!(table.contains("停稳出图耗时"));
        assert!(table.contains("峰值内存"));
        assert!(table.contains("-4.10 pp"));
        assert!(table.contains("-50.0%"));
    }
}
