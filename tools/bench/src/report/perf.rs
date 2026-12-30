use crate::core::{metrics, now_timestamp, validate_profile};
use anyhow::{Context, Result, bail, ensure};
use clap::ValueEnum;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    fmt::Write as _,
    fs,
    io::{self, IsTerminal},
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SceneTier {
    Core,
    Extended,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
pub enum Suite {
    #[default]
    Core,
    Extended,
    All,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Scene {
    Package,
    Startup,
    Idle,
    #[value(name = "1080p")]
    Hd,
    #[value(name = "4k")]
    Uhd,
    Opening,
    Switch,
    Hidden,
    #[value(name = "detail-ui")]
    DetailUi,
    #[value(name = "idle-anim")]
    IdleAnim,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SceneSpec {
    pub scene: Scene,
    pub name: &'static str,
    pub tier: SceneTier,
    pub default_runs: u32,
    pub fixture_size: Option<&'static str>,
    pub worker_scenario: Option<&'static str>,
    pub sample_secs: Option<u64>,
    pub cpu_metric: Option<&'static str>,
    pub memory_metric: Option<&'static str>,
    pub parse_switch_trace: bool,
}

pub const SCENES: &[SceneSpec] = &[
    SceneSpec {
        scene: Scene::Package,
        name: "package",
        tier: SceneTier::Core,
        default_runs: 1,
        fixture_size: None,
        worker_scenario: None,
        sample_secs: None,
        cpu_metric: None,
        memory_metric: None,
        parse_switch_trace: false,
    },
    SceneSpec {
        scene: Scene::Startup,
        name: "startup",
        tier: SceneTier::Core,
        default_runs: 5,
        fixture_size: None,
        worker_scenario: None,
        sample_secs: None,
        cpu_metric: None,
        memory_metric: None,
        parse_switch_trace: false,
    },
    SceneSpec {
        scene: Scene::Idle,
        name: "idle",
        tier: SceneTier::Core,
        default_runs: 3,
        fixture_size: None,
        worker_scenario: None,
        sample_secs: None,
        cpu_metric: None,
        memory_metric: None,
        parse_switch_trace: false,
    },
    SceneSpec {
        scene: Scene::Hd,
        name: "1080p",
        tier: SceneTier::Core,
        default_runs: 3,
        fixture_size: Some("1920x1080"),
        worker_scenario: None,
        sample_secs: None,
        cpu_metric: None,
        memory_metric: None,
        parse_switch_trace: false,
    },
    SceneSpec {
        scene: Scene::Uhd,
        name: "4k",
        tier: SceneTier::Core,
        default_runs: 3,
        fixture_size: Some("3840x2160"),
        worker_scenario: None,
        sample_secs: None,
        cpu_metric: None,
        memory_metric: None,
        parse_switch_trace: false,
    },
    SceneSpec {
        scene: Scene::Opening,
        name: "opening",
        tier: SceneTier::Core,
        default_runs: 10,
        fixture_size: Some("1920x1080"),
        worker_scenario: None,
        sample_secs: None,
        cpu_metric: None,
        memory_metric: None,
        parse_switch_trace: false,
    },
    SceneSpec {
        scene: Scene::Switch,
        name: "switch",
        tier: SceneTier::Extended,
        default_runs: 3,
        fixture_size: Some("1920x1080"),
        worker_scenario: Some("switch"),
        sample_secs: None,
        cpu_metric: None,
        memory_metric: None,
        parse_switch_trace: true,
    },
    SceneSpec {
        scene: Scene::Hidden,
        name: "hidden",
        tier: SceneTier::Extended,
        default_runs: 2,
        fixture_size: Some("1920x1080"),
        worker_scenario: Some("hidden"),
        sample_secs: Some(5),
        cpu_metric: Some("Hidden CPU %"),
        memory_metric: Some("Hidden Memory MB"),
        parse_switch_trace: false,
    },
    SceneSpec {
        scene: Scene::DetailUi,
        name: "detail-ui",
        tier: SceneTier::Extended,
        default_runs: 3,
        fixture_size: Some("1920x1080"),
        worker_scenario: Some("detail-ui"),
        sample_secs: None,
        cpu_metric: None,
        memory_metric: None,
        parse_switch_trace: false,
    },
    SceneSpec {
        scene: Scene::IdleAnim,
        name: "idle-anim",
        tier: SceneTier::Extended,
        default_runs: 2,
        fixture_size: None,
        worker_scenario: Some("idle-anim"),
        sample_secs: Some(4),
        cpu_metric: Some("Idle anim CPU %"),
        memory_metric: Some("Idle anim Memory MB"),
        parse_switch_trace: false,
    },
];

impl Scene {
    pub const fn spec(self) -> &'static SceneSpec {
        let index = match self {
            Self::Package => 0,
            Self::Startup => 1,
            Self::Idle => 2,
            Self::Hd => 3,
            Self::Uhd => 4,
            Self::Opening => 5,
            Self::Switch => 6,
            Self::Hidden => 7,
            Self::DetailUi => 8,
            Self::IdleAnim => 9,
        };
        &SCENES[index]
    }
}

pub fn is_registered_scene(name: &str) -> bool {
    SCENES.iter().any(|spec| spec.name == name)
}

pub fn scene_names() -> impl Iterator<Item = &'static str> {
    SCENES.iter().map(|spec| spec.name)
}

pub fn selected_scenes(suite: Suite, only: &[Scene]) -> Vec<Scene> {
    if !only.is_empty() {
        return SCENES
            .iter()
            .map(|spec| spec.scene)
            .filter(|scene| only.contains(scene))
            .collect();
    }
    match suite {
        Suite::Core => SCENES
            .iter()
            .filter(|spec| spec.tier == SceneTier::Core)
            .map(|spec| spec.scene)
            .collect(),
        Suite::Extended => SCENES
            .iter()
            .filter(|spec| spec.tier == SceneTier::Extended)
            .map(|spec| spec.scene)
            .collect(),
        Suite::All => SCENES.iter().map(|spec| spec.scene).collect(),
    }
}

#[derive(Default, Serialize, Deserialize)]
pub struct Round {
    pub values: BTreeMap<String, f64>,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub samples: Vec<metrics::Sample>,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub delays_us: Vec<u64>,
}

impl Round {
    pub fn add(&mut self, key: &str, value: f64) {
        self.values.insert(key.into(), value);
    }
}

#[derive(Serialize, Deserialize)]
pub struct Record {
    pub version: String,
    pub commit: String,
    pub time: String,
    pub conditions: Value,
    pub rounds: Vec<Round>,
}

pub type Report = BTreeMap<String, Record>;

pub struct PerfStore {
    pub root: PathBuf,
    legacy_macos_fallback: bool,
}

impl PerfStore {
    pub fn new(root: impl Into<PathBuf>, legacy_macos_fallback: bool) -> Self {
        Self { root: root.into(), legacy_macos_fallback }
    }

    pub fn default_root() -> Self {
        Self::new("outputs/perf", cfg!(target_os = "macos"))
    }

    pub fn baseline_path(&self, profile: &str) -> PathBuf {
        self.root.join("baselines").join(format!("{profile}.json"))
    }

    pub fn latest_path(&self, profile: &str) -> PathBuf {
        self.root.join("latest").join(format!("{profile}.json"))
    }

    pub fn history_dir(&self, profile: &str) -> PathBuf {
        self.root.join("history").join(profile)
    }

    pub fn history_path(&self, profile: &str, time: &str, micros: u64) -> PathBuf {
        self.history_dir(profile)
            .join(format!("{time}-{}.json", micros % 1_000_000))
    }

    pub fn load_baseline(&self, profile: &str) -> Result<Report> {
        let primary = self.baseline_path(profile);
        if primary.try_exists()? {
            return read_report(&primary);
        }
        if self.legacy_macos_fallback {
            let legacy = self.root.join("baseline.json");
            if legacy.try_exists()? {
                return read_report(&legacy);
            }
        }
        Ok(Report::new())
    }

    pub fn load_latest(&self, profile: &str) -> Result<Report> {
        let primary = self.latest_path(profile);
        if primary.try_exists()? {
            return read_report(&primary);
        }
        if self.legacy_macos_fallback {
            let legacy = self.root.join("latest.json");
            if legacy.try_exists()? {
                return read_report(&legacy);
            }
        }
        bail!(
            "缺少最新采样结果 {}，请先运行 scripts/bench perf 或 scripts/bench perf import",
            primary.display()
        )
    }
}

pub fn read_report(path: &Path) -> Result<Report> {
    let bytes = fs::read(path).with_context(|| format!("读取 {}", path.display()))?;
    serde_json::from_slice(&bytes).with_context(|| format!("解析 {}", path.display()))
}

pub fn save(path: &Path, report: &Report) -> Result<()> {
    let parent = path.parent().context("缺少报告目录")?;
    fs::create_dir_all(parent)?;
    let mut file = tempfile::NamedTempFile::new_in(parent)?;
    serde_json::to_writer_pretty(&mut file, report)?;
    file.persist(path)?;
    Ok(())
}

pub fn validate_report(report: &Report) -> Result<()> {
    ensure!(!report.is_empty(), "采样报告为空");
    for (scene, record) in report {
        ensure!(is_registered_scene(scene), "不支持的场景：{scene}");
        ensure!(!record.rounds.is_empty(), "场景 {scene} 缺少采样轮次");
        let keys: Vec<&String> = record.rounds[0].values.keys().collect();
        ensure!(!keys.is_empty(), "场景 {scene} 缺少指标值");
        for round in &record.rounds {
            ensure!(
                round.values.len() == keys.len() && keys.iter().all(|k| round.values.contains_key(*k)),
                "场景 {scene} 各轮指标字段不一致"
            );
            ensure!(round.values.values().all(|v| v.is_finite()), "场景 {scene} 包含非有限数值");
        }
    }
    Ok(())
}

pub fn ordered_scenes(report: &Report) -> Vec<(&str, &Record)> {
    scene_names()
        .filter_map(|name| report.get(name).map(|record| (name, record)))
        .collect()
}

fn format_change(key: &str, old: f64, now: f64) -> String {
    let delta = now - old;
    if key.ends_with("CPU %") && old < 1. {
        format!("{:+.2} pp", if delta.abs() < 0.005 { 0. } else { delta })
    } else if old == 0.
        || key.starts_with("Delays")
        || key.ends_with("redraws")
        || key.ends_with("cold starts")
        || key.ends_with("video frames")
    {
        format!("{:+.2}", if delta.abs() < 0.005 { 0. } else { delta })
    } else {
        let pct = delta / old * 100.;
        format!("{:+.1}%", if pct.abs() < 0.05 { 0. } else { pct })
    }
}

pub fn show(name: &str, record: &Record, prior: Option<&Record>) -> Result<()> {
    println!(
        "\n{name:<22} {:>12} {:>12} {:>12} {:>12}",
        "Baseline", "Current", "Worst", "Change"
    );
    let comparable = prior.filter(|old| old.conditions == record.conditions);
    if let Some(old) = comparable {
        println!("基线 v{} · {}", old.version, old.time);
    } else if prior.is_some() {
        println!("测试环境或采样条件不同，跳过对比");
    }
    for key in record.rounds.first().context("缺少采样")?.values.keys() {
        let values = |r: &Record| {
            metrics::median(r.rounds.iter().filter_map(|round| round.values.get(key).copied()))
        };
        let now = values(record).context("无有效结果")?;
        let worst = record
            .rounds
            .iter()
            .filter_map(|round| round.values.get(key).copied())
            .fold(0., f64::max);
        let mut change = String::from("—");
        let mut base = String::from("—");
        if let Some(old) = comparable.and_then(values) {
            base = format!("{old:.2}");
            let delta = now - old;
            let pct = if old > 0. {
                delta / old * 100.
            } else {
                delta.signum() * 100.
            };
            change = format_change(key, old, now);
            let color = if delta.abs() < 0.1 || pct.abs() < 5. {
                0
            } else if delta < 0. {
                32
            } else if pct < 15. {
                33
            } else {
                31
            };
            if color != 0 && io::stdout().is_terminal() {
                change = format!("\x1b[{color}m{change:>12}\x1b[0m");
            }
        }
        println!("{key:<22} {base:>12} {now:>12.2} {worst:>12.2} {change:>12}");
    }
    Ok(())
}

pub fn show_report(profile: &str, current: &Report, prior: &Report) -> Result<()> {
    let first = ordered_scenes(current).into_iter().next().context("采样报告为空")?.1;
    println!("GiliGili {} · {} · {}", first.version, profile, first.time);
    for (name, record) in ordered_scenes(current) {
        show(name, record, prior.get(name))?;
    }
    Ok(())
}

pub fn render_pair_markdown(
    baseline: &Report,
    candidate: &Report,
    allow_env_diff: bool,
) -> Result<String> {
    let mut md = String::new();
    let cand_first = ordered_scenes(candidate).into_iter().next().context("候选报告为空")?.1;
    let base_first = ordered_scenes(baseline).into_iter().next().context("基线报告为空")?.1;
    writeln!(
        md,
        "# 回归性能对比\n\n基线 v{} ({}) → 候选 v{} ({})\n",
        base_first.version, base_first.time, cand_first.version, cand_first.time
    )?;
    for (name, record) in ordered_scenes(candidate) {
        let prior = baseline.get(name);
        let comparable = prior.filter(|old| allow_env_diff || old.conditions == record.conditions);
        writeln!(md, "## {name}\n")?;
        if prior.is_some() && comparable.is_none() {
            writeln!(
                md,
                "测试环境或采样条件不同，已跳过基线对比（传 `--allow-env-diff` 可强制对比）。\n"
            )?;
        }
        writeln!(md, "| 指标 | Baseline | Current | Worst | Change |")?;
        writeln!(md, "|:--|--:|--:|--:|--:|")?;
        for key in record.rounds.first().context("缺少采样")?.values.keys() {
            let values = |r: &Record| {
                metrics::median(r.rounds.iter().filter_map(|round| round.values.get(key).copied()))
            };
            let now = values(record).context("无有效结果")?;
            let worst = record
                .rounds
                .iter()
                .filter_map(|round| round.values.get(key).copied())
                .fold(0., f64::max);
            let (base_col, change_col) = match comparable.and_then(values) {
                Some(old) => (format!("{old:.2}"), format_change(key, old, now)),
                None => ("—".into(), "—".into()),
            };
            writeln!(md, "| {key} | {base_col} | {now:.2} | {worst:.2} | {change_col} |")?;
        }
        md.push('\n');
    }
    Ok(md)
}

pub fn update_baseline(
    store: &PerfStore,
    profile: &str,
    mut prior: Report,
    current: Report,
) -> Result<()> {
    let names = ordered_scenes(&current)
        .into_iter()
        .map(|(name, _)| name)
        .collect::<Vec<_>>()
        .join(", ");
    prior.extend(current);
    let baseline = store.baseline_path(profile);
    save(&baseline, &prior)?;
    println!("已更新 {} · {names}", baseline.display());
    Ok(())
}

pub fn run_baseline(store: &PerfStore, profile: &str) -> Result<()> {
    let profile = validate_profile(profile)?;
    let prior = store.load_baseline(profile)?;
    let current = store.load_latest(profile)?;
    validate_report(&current)?;
    update_baseline(store, profile, prior, current)
}

pub fn run_import(store: &PerfStore, path: &Path, profile: &str, update: bool) -> Result<()> {
    import_report(store, read_report(path)?, profile, update)
}

pub fn import_report(
    store: &PerfStore,
    current: Report,
    profile: &str,
    should_update_baseline: bool,
) -> Result<()> {
    let profile = validate_profile(profile)?;
    validate_report(&current)?;
    let prior = store.load_baseline(profile)?;
    show_report(profile, &current, &prior)?;
    let stamp = now_timestamp();
    let history = store.history_path(profile, &stamp, metrics::unix_micros());
    let latest = store.latest_path(profile);
    save(&history, &current)?;
    save(&latest, &current)?;
    println!("已导入 {}", latest.display());
    if should_update_baseline {
        update_baseline(store, profile, prior, current)?;
    }
    Ok(())
}

pub fn run_compare(store: &PerfStore, profile: &str, candidate: Option<&Path>) -> Result<()> {
    let profile = validate_profile(profile)?;
    let prior = store.load_baseline(profile)?;
    let current = match candidate {
        Some(path) => read_report(path)?,
        None => store.load_latest(profile)?,
    };
    validate_report(&current)?;
    show_report(profile, &current, &prior)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample_record(metric: &str, value: f64, scenario: Option<&str>) -> Record {
        let mut round = Round::default();
        round.add(metric, value);
        Record {
            version: "0.1.24".into(),
            commit: "abc".into(),
            time: "2026-12-26-120000".into(),
            conditions: match scenario {
                Some(name) => json!({"runtime": "linux", "scenario": name}),
                None => json!({"runtime": "linux"}),
            },
            rounds: vec![round],
        }
    }

    #[test]
    fn scene_registry_matches_enum_variants_and_invariants() {
        assert_eq!(SCENES.len(), Scene::value_variants().len());
        for &scene in Scene::value_variants() {
            let spec = scene.spec();
            assert_eq!(spec.scene, scene);
            assert_eq!(
                scene.to_possible_value().map(|value| value.get_name().to_owned()),
                Some(spec.name.to_owned())
            );
            assert!(spec.default_runs >= 1);
            match spec.tier {
                SceneTier::Core => {
                    assert!(spec.worker_scenario.is_none());
                    assert!(spec.sample_secs.is_none());
                }
                SceneTier::Extended => {
                    assert_eq!(spec.worker_scenario, Some(spec.name));
                }
            }
            if spec.sample_secs.is_some() {
                assert!(spec.cpu_metric.is_some());
                assert!(spec.memory_metric.is_some());
            }
        }
    }

    #[test]
    fn selected_scenes_respects_suites_and_canonical_order() {
        assert_eq!(
            selected_scenes(Suite::Core, &[]),
            vec![
                Scene::Package,
                Scene::Startup,
                Scene::Idle,
                Scene::Hd,
                Scene::Uhd,
                Scene::Opening,
            ]
        );
        assert_eq!(
            selected_scenes(Suite::Extended, &[]),
            vec![Scene::Switch, Scene::Hidden, Scene::DetailUi, Scene::IdleAnim]
        );
        assert_eq!(selected_scenes(Suite::All, &[]).len(), SCENES.len());
        assert_eq!(
            selected_scenes(Suite::Core, &[Scene::IdleAnim, Scene::Idle, Scene::Startup, Scene::Idle]),
            vec![Scene::Startup, Scene::Idle, Scene::IdleAnim]
        );
        assert_eq!(selected_scenes(Suite::Extended, &[Scene::Package]), vec![Scene::Package]);
    }

    #[test]
    fn formats_cpu_pp_and_zero_baseline_count_deltas() {
        assert_eq!(format_change("CPU %", 0.4, 0.75), "+0.35 pp");
        assert_eq!(format_change("Hidden CPU %", 0.2, 0.201), "+0.00 pp");
        assert_eq!(format_change("Idle anim CPU %", 0.0, 0.5), "+0.50 pp");
        assert_eq!(format_change("CPU %", 10.0, 12.0), "+20.0%");

        assert_eq!(format_change("Delays >50ms", 0.0, 0.0), "+0.00");
        assert_eq!(format_change("Hover outer redraws", 0.0, 2.0), "+2.00");
        assert_eq!(format_change("Worker cold starts", 0.0, 1.0), "+1.00");
        assert_eq!(format_change("Hidden video frames", 1.0, 0.0), "-1.00");
        assert_eq!(format_change("Offscreen wakes / s", 0.0, 0.0), "+0.00");
        assert_eq!(format_change("Switch to frame ms", 50.0, 40.0), "-20.0%");
    }

    #[test]
    fn validates_and_orders_core_and_extended_reports_with_store_roundtrip() -> Result<()> {
        let mut combined = Report::new();
        combined.insert("idle-anim".into(), sample_record("Idle anim CPU %", 0.3, Some("idle-anim")));
        combined.insert("switch".into(), sample_record("Worker cold starts", 0.0, Some("switch")));
        combined.insert("startup".into(), sample_record("Window ms", 180.0, None));
        combined.insert("hidden".into(), sample_record("Hidden video frames", 0.0, Some("hidden")));
        combined.insert(
            "detail-ui".into(),
            sample_record("Hover outer redraws", 0.0, Some("detail-ui")),
        );
        combined.insert("1080p".into(), sample_record("CPU %", 8.5, None));

        validate_report(&combined)?;
        let order: Vec<&str> = ordered_scenes(&combined).into_iter().map(|(name, _)| name).collect();
        assert_eq!(order, vec!["startup", "1080p", "switch", "hidden", "detail-ui", "idle-anim"]);

        let mut invalid = Report::new();
        invalid.insert("unknown-scene".into(), sample_record("CPU %", 1.0, None));
        assert!(validate_report(&invalid).is_err());

        let dir = tempfile::tempdir()?;
        let store = PerfStore::new(dir.path(), false);
        let core_path = dir.path().join("core.json");
        let mut core = Report::new();
        core.insert("startup".into(), sample_record("Window ms", 190.0, None));
        save(&core_path, &core)?;
        run_import(&store, &core_path, "linux-x86_64-weston", true)?;

        let ext_path = dir.path().join("extended.json");
        let mut ext = Report::new();
        ext.insert("switch".into(), sample_record("Worker cold starts", 0.0, Some("switch")));
        ext.insert("idle-anim".into(), sample_record("Idle anim CPU %", 0.25, Some("idle-anim")));
        save(&ext_path, &ext)?;
        run_import(&store, &ext_path, "linux-x86_64-weston", true)?;

        let baseline = store.load_baseline("linux-x86_64-weston")?;
        validate_report(&baseline)?;
        let baseline_order: Vec<&str> =
            ordered_scenes(&baseline).into_iter().map(|(name, _)| name).collect();
        assert_eq!(baseline_order, vec!["startup", "switch", "idle-anim"]);
        run_compare(&store, "linux-x86_64-weston", Some(&ext_path))?;
        Ok(())
    }

    #[test]
    fn validates_profile_names_and_multi_profile_import_baseline_flow() -> Result<()> {
        assert!(validate_profile("linux-x86_64-weston").is_ok());
        assert!(validate_profile("android-device-exo").is_ok());
        assert!(validate_profile("../escape").is_err());
        assert!(validate_profile("a/b").is_err());
        assert!(validate_profile("").is_err());

        let dir = tempfile::tempdir()?;
        let store = PerfStore::new(dir.path(), true);
        let mut legacy = Report::new();
        let mut r = Round::default();
        r.add("Window ms", 200.0);
        legacy.insert(
            "startup".into(),
            Record {
                version: "0.1.24".into(),
                commit: "abc".into(),
                time: "2026-12-25-100000".into(),
                conditions: json!({"runtime": "android"}),
                rounds: vec![r],
            },
        );
        save(&dir.path().join("baseline.json"), &legacy)?;
        let loaded_legacy = store.load_baseline("macos-aarch64-native")?;
        assert!(loaded_legacy.contains_key("startup"));

        let incoming = dir.path().join("incoming.json");
        let mut mobile = Report::new();
        let mut mr = Round::default();
        mr.add("Window ms", 180.0);
        mobile.insert(
            "startup".into(),
            Record {
                version: "0.1.24".into(),
                commit: "def".into(),
                time: "2026-12-26-120000".into(),
                conditions: json!({"runtime": "android", "engine": "exo"}),
                rounds: vec![mr],
            },
        );
        save(&incoming, &mobile)?;

        run_import(&store, &incoming, "android-device-exo", false)?;
        assert!(store.latest_path("android-device-exo").is_file());
        assert!(!store.baseline_path("android-device-exo").exists());

        run_baseline(&store, "android-device-exo")?;
        assert!(store.baseline_path("android-device-exo").is_file());
        run_compare(&store, "android-device-exo", None)?;

        run_import(&store, &incoming, "tvos-sim", true)?;
        assert!(store.baseline_path("tvos-sim").is_file());
        Ok(())
    }
}
