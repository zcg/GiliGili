use super::mobile;
use crate::{
    android::{Device, Info, Target, adb, aggregate, cool_down, playback, sample},
    core::{app_version, nonnegative, positive, process},
    report::perf::{Round, Scene},
};
use anyhow::{Context, Result, bail, ensure};
use clap::Args;
use serde_json::json;
use std::path::{Path, PathBuf};

#[derive(Args)]
#[group(skip)]
pub(super) struct Options {
    #[command(flatten)]
    target: Target,
    #[command(flatten)]
    perf: mobile::Options,
    #[arg(long, value_parser = ["exo", "mpv"], default_value = "exo")]
    engine: String,
    #[arg(long)]
    apk: Option<PathBuf>,
    #[arg(long, value_parser = clap::value_parser!(u8).range(0..=6), default_value_t = 0)]
    max_thermal: u8,
    #[arg(long, value_parser = nonnegative, default_value_t = 60.0)]
    thermal_wait: f64,
    #[arg(long, value_parser = nonnegative, default_value_t = 5.0)]
    cooldown: f64,
    #[arg(long, value_parser = nonnegative, default_value_t = 3.0)]
    settle: f64,
    #[arg(long, value_parser = positive, default_value_t = 1.0)]
    interval: f64,
    #[arg(long, value_parser = nonnegative, default_value_t = 60.0)]
    wait_playback: f64,
    #[arg(long, help = "指定哔哩哔哩 HTTPS 地址，否则提示手动启动播放")]
    playback_url: Option<String>,
}

fn resolve_apk(apk: Option<PathBuf>, device: &str) -> Result<Option<PathBuf>> {
    let available = |path: &PathBuf| path.metadata().is_ok_and(|m| m.is_file() && m.len() > 0);
    if let Some(path) = apk {
        ensure!(available(&path), "APK 不存在或为空");
        return Ok(Some(path));
    }
    let variant = if device == "GiliGiliTV" { "tv" } else { "release" };
    Ok([
        (variant, "arm64-v8a"),
        (variant, "universal"),
        (variant, "x86_64"),
        ("debug", "arm64-v8a"),
        ("debug", "x86_64"),
    ]
    .into_iter()
    .map(|(kind, abi)| PathBuf::from(format!("dist/GiliGili-{kind}-{abi}.apk")))
    .find(available))
}

fn measure(d: &Device, args: &Options, plan: &mobile::Plan) -> Result<Round> {
    let mut round = Round::default();
    let mut rows = Vec::new();
    match plan.scene {
        Scene::Startup => {
            sample::startup(d, "cold", "recreate", 1, args.settle, &mut rows)?;
            let row = rows
                .first()
                .filter(|row| row["valid_for_requested_kind"] == true)
                .context("冷启动条件不符")?;
            let latency = row["home"]["submitted_ms"]
                .as_f64()
                .or_else(|| row["total_ms"].as_f64())
                .context("缺少冷启动耗时")?;
            round.add("Window ms", latency);
            return Ok(round);
        }
        Scene::Idle => {
            d.stop()?;
            d.start(false)?;
        }
        Scene::Hd | Scene::Uhd | Scene::Opening => {
            let url = &plan.video.as_ref().context("缺少测试视频")?.url;
            let prompt_stderr = args.perf.out.as_deref() == Some(Path::new("-"));
            if let Some(latency) = playback(
                d,
                args.playback_url.as_deref(),
                prompt_stderr,
                args.wait_playback,
                url,
                plan.scene == Scene::Opening,
            )? {
                round.add("Media to frame ms", latency);
                return Ok(round);
            }
        }
        Scene::Package => bail!("安装包无需设备采样"),
        Scene::Switch | Scene::Hidden | Scene::DetailUi | Scene::IdleAnim => {
            bail!("移动端暂不支持扩展场景：{}", plan.scene.spec().name)
        }
    }
    process::sleep(plan.warmup)?;
    sample::collect(d, "passive", plan.sample_seconds, args.interval, &mut rows, |_| Ok(()))?;
    aggregate(&rows)
}

pub(super) fn run(args: Options) -> Result<()> {
    ensure!(
        args.playback_url.as_deref().is_none_or(adb::allowed_url),
        "拒绝非许可播放地址"
    );
    let d = Device::new(&args.target)?;
    let info = Info::read(&d)?;
    let package = resolve_apk(args.apk.clone(), &info.label)?;
    let profile = info.profile(&args.engine);
    let refresh = d.refresh()["hz"].as_f64().map(|hz| (hz * 10.0).round() / 10.0);
    let conditions = json!({"target":info.label,"sdk":info.sdk,"cpu_count":info.cores,
        "engine":args.engine,"refresh_hz":refresh,"memory_metric":"pss_mb","thermal_gate":args.max_thermal});
    let fallback_version = app_version();
    let version = info.version.as_deref().unwrap_or(&fallback_version);
    mobile::run(&args.perf, &profile, version, conditions, package, |plan, _| {
        let rounds = || {
            (0..plan.runs)
                .map(|index| {
                    if index > 0 {
                        process::sleep(args.cooldown)?;
                    }
                    cool_down(&d, args.max_thermal, args.thermal_wait)?;
                    measure(&d, &args, plan)
                })
                .collect()
        };
        match &plan.video {
            Some(server) => d.reverse(server.port, rounds),
            None => rounds(),
        }
    })
}
