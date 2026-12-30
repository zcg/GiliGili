pub mod android;
pub mod perf;
mod render;
pub mod showcase;

use anyhow::{Context, Result, bail, ensure};
use clap::Args;
use serde_json::Value;
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Args)]
pub struct CompareArgs {
    #[arg(long, help = "目标配置档名称（对比 outputs/perf/baselines/<profile>.json）")]
    pub profile: Option<String>,
    #[arg(
        value_name = "FILE",
        help = "两份报告对比时为基线 JSON；指定 --profile 时为可选候选 JSON"
    )]
    pub first: Option<PathBuf>,
    #[arg(
        value_name = "CANDIDATE",
        requires = "first",
        conflicts_with = "profile",
        help = "候选报告 JSON"
    )]
    pub second: Option<PathBuf>,
    #[arg(long, help = "允许测试环境、设备或轮数口径不同（跨环境参考）")]
    pub allow_env_diff: bool,
    #[arg(long, value_name = "FILE", help = "将对比 Markdown 写入指定文件")]
    pub out: Option<PathBuf>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReportKind {
    Showcase,
    HomeScroll,
    Flow,
    Perf,
}

impl ReportKind {
    fn label(self) -> &'static str {
        match self {
            Self::Showcase => "desktop benchmark",
            Self::HomeScroll => "android home-scroll",
            Self::Flow => "android flow",
            Self::Perf => "perf regression",
        }
    }
}

fn detect_kind(value: &Value) -> Result<ReportKind> {
    let obj = value.as_object().context("报告 JSON 必须是对象")?;
    if obj.get("clients").is_some_and(Value::is_array) {
        return Ok(ReportKind::Showcase);
    }
    if obj.get("scene").and_then(Value::as_str) == Some("home-scroll") {
        return Ok(ReportKind::HomeScroll);
    }
    if obj.get("metrics").is_some_and(Value::is_object)
        && obj.get("conditions").and_then(|c| c.get("swipes_per_tab")).is_some()
    {
        return Ok(ReportKind::Flow);
    }
    if !obj.is_empty() && obj.keys().all(|k| perf::is_registered_scene(k)) {
        return Ok(ReportKind::Perf);
    }
    bail!("无法识别报告 JSON 格式（支持 desktop benchmark、perf、home-scroll、flow 报告）")
}

fn read_value(path: &Path) -> Result<Value> {
    let bytes = fs::read(path).with_context(|| format!("读取 {}", path.display()))?;
    serde_json::from_slice(&bytes).with_context(|| format!("解析 {}", path.display()))
}

fn write_output(out: Option<&Path>, text: &str) -> Result<()> {
    if let Some(path) = out {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, text).with_context(|| format!("写入 {}", path.display()))?;
        println!("{}", path.display());
    } else {
        print!("{text}");
    }
    Ok(())
}

pub fn render_file_comparison(
    baseline: &Path,
    candidate: &Path,
    allow_env_diff: bool,
) -> Result<String> {
    let base_val = read_value(baseline)?;
    let cand_val = read_value(candidate)?;
    let base_kind = detect_kind(&base_val)?;
    let cand_kind = detect_kind(&cand_val)?;
    ensure!(
        base_kind == cand_kind,
        "报告类型不一致：基线为 {}，候选为 {}",
        base_kind.label(),
        cand_kind.label()
    );
    match base_kind {
        ReportKind::Showcase => {
            let base: showcase::Benchmark = serde_json::from_value(base_val)?;
            let cand: showcase::Benchmark = serde_json::from_value(cand_val)?;
            showcase::render_comparison(&base, &cand, allow_env_diff)
        }
        ReportKind::HomeScroll => {
            let base: android::HomeScrollReport = serde_json::from_value(base_val)?;
            let cand: android::HomeScrollReport = serde_json::from_value(cand_val)?;
            Ok(android::render_home_scroll_comparison(&base, &cand))
        }
        ReportKind::Flow => {
            let base: android::FlowReport = serde_json::from_value(base_val)?;
            let cand: android::FlowReport = serde_json::from_value(cand_val)?;
            android::render_flow_comparison(&base, &cand, allow_env_diff)
        }
        ReportKind::Perf => {
            let base: perf::Report = serde_json::from_value(base_val)?;
            let cand: perf::Report = serde_json::from_value(cand_val)?;
            perf::validate_report(&base)?;
            perf::validate_report(&cand)?;
            perf::render_pair_markdown(&base, &cand, allow_env_diff)
        }
    }
}

pub fn compare(args: CompareArgs) -> Result<()> {
    if let Some(profile) = args.profile.as_deref() {
        ensure!(args.second.is_none(), "--profile 模式最多只能指定一个候选报告路径");
        let store = perf::PerfStore::default_root();
        return perf::run_compare(&store, profile, args.first.as_deref());
    }
    let (Some(baseline), Some(candidate)) = (args.first.as_deref(), args.second.as_deref()) else {
        bail!("请提供两份报告路径 <BASELINE> <CANDIDATE>，或使用 --profile <PROFILE> [CANDIDATE]");
    };
    let rendered = render_file_comparison(baseline, candidate, args.allow_env_diff)?;
    write_output(args.out.as_deref(), &rendered)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::TargetName;
    use serde_json::json;

    #[test]
    fn auto_detects_and_compares_all_legacy_and_current_report_formats() -> Result<()> {
        let dir = tempfile::tempdir()?;

        let published = showcase::Benchmark::published()?;
        let base_show = dir.path().join("bench-a.json");
        let cand_show = dir.path().join("bench-b.json");
        fs::write(&base_show, serde_json::to_vec(&published)?)?;
        let mut updated = showcase::Benchmark::published()?;
        updated.clients.retain(|c| c.name == TargetName::Giligili);
        updated.clients[0].version = "0.1.25".into();
        fs::write(&cand_show, serde_json::to_vec(&updated)?)?;
        let show_md = render_file_comparison(&base_show, &cand_show, true)?;
        assert!(show_md.contains("| 指标 | 0.1.24 | 0.1.25 | 变化幅度 |"));

        let hs_base = dir.path().join("hs-a.json");
        let hs_cand = dir.path().join("hs-b.json");
        let hs = |ver: &str, cpu: f64| {
            json!({
                "schema": 1,
                "scene": "home-scroll",
                "fixture": "home-scroll-v1-n180",
                "version": ver,
                "commit": "abc",
                "time": "2026-12-28-140000",
                "profile": "android-ace3-home-scroll",
                "conditions": {},
                "summary": {
                    "cpu_percent": cpu,
                    "frame_p95_ms": 10.0,
                    "jank_percent": 1.0,
                    "settle_image_ms": 100.0,
                    "peak_memory_mb": 200.0
                },
                "rounds": []
            })
        };
        fs::write(&hs_base, serde_json::to_vec(&hs("0.1.25", 40.0))?)?;
        fs::write(&hs_cand, serde_json::to_vec(&hs("current", 30.0))?)?;
        let hs_md = render_file_comparison(&hs_base, &hs_cand, false)?;
        assert!(hs_md.contains("处理器占用") && hs_md.contains("-25.0%"));

        let flow_base = dir.path().join("flow-a.json");
        let flow_cand = dir.path().join("flow-b.json");
        let flow = |label: &str, peak: f64| {
            json!({
                "schema": 1,
                "label": label,
                "version": label,
                "commit": "abc",
                "time": "2026-12-28 14:00:00",
                "conditions": {
                    "device": "GiliGiliPhone",
                    "sdk": 36,
                    "display": [1080, 2400],
                    "rounds": 3,
                    "swipes_per_tab": 4,
                    "fullscreen_settle_s": 3.0,
                    "background_settle_s": 3.0,
                    "memory_metric": "pss_mb",
                    "image_metric": "native_allocations_bitmap_mb"
                },
                "metrics": {
                    "scroll_peak_mb": peak,
                    "fullscreen_image_mb": 20.0,
                    "fullscreen_resident_mb": 250.0,
                    "background_mb": 220.0,
                    "multi_round_net_growth_mb": 5.0
                },
                "rounds": []
            })
        };
        fs::write(&flow_base, serde_json::to_vec(&flow("v0.1.25", 300.0))?)?;
        fs::write(&flow_cand, serde_json::to_vec(&flow("current", 270.0))?)?;
        let flow_md = render_file_comparison(&flow_base, &flow_cand, false)?;
        assert!(flow_md.contains("刷屏峰值内存（MB）") && flow_md.contains("-10.0%"));

        let perf_base = dir.path().join("perf-a.json");
        let perf_cand = dir.path().join("perf-b.json");
        let perf_doc = |ver: &str, ms: f64| {
            json!({
                "startup": {
                    "version": ver,
                    "commit": "abc",
                    "time": "2026-12-28-140000",
                    "conditions": {"runtime": "linux"},
                    "rounds": [{"values": {"Window ms": ms}}]
                }
            })
        };
        fs::write(&perf_base, serde_json::to_vec(&perf_doc("0.1.24", 200.0))?)?;
        fs::write(&perf_cand, serde_json::to_vec(&perf_doc("0.1.25", 160.0))?)?;
        let perf_md = render_file_comparison(&perf_base, &perf_cand, false)?;
        assert!(perf_md.contains("startup") && perf_md.contains("-20.0%"));

        assert!(render_file_comparison(&base_show, &hs_cand, true).is_err());
        Ok(())
    }
}
