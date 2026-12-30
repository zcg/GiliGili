use crate::{
    core::{
        cli_profile, git_commit, media, metrics, nonnegative, now_timestamp, positive, sha256_file,
        validate_profile,
    },
    platform::check_interrupted,
    report::perf::{
        PerfStore, Record, Report, Round, Scene, Suite, save, selected_scenes, validate_report,
    },
};
use anyhow::{Context, Result, ensure};
use clap::{Args, ValueEnum};
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};

pub use media::Video;

#[derive(Args, Default)]
#[group(skip)]
pub struct Options {
    #[arg(long, value_enum, value_delimiter = ',')]
    pub only: Vec<Scene>,
    #[arg(long, value_parser = clap::value_parser!(u32).range(1..=1000))]
    pub runs: Option<u32>,
    #[arg(long, value_parser = cli_profile)]
    pub profile: Option<String>,
    #[arg(long, help = "保存 JSON 报告，使用 - 写入标准输出")]
    pub out: Option<PathBuf>,
    #[arg(long, value_parser = nonnegative)]
    pub warmup: Option<f64>,
    #[arg(long, value_parser = positive)]
    pub sample_seconds: Option<f64>,
}

pub struct Plan {
    pub scene: Scene,
    pub runs: u32,
    pub video: Option<Video>,
    pub warmup: f64,
    pub sample_seconds: f64,
}

fn package_bytes(path: &Path) -> Result<u64> {
    if path.is_file() {
        return Ok(path.metadata()?.len());
    }
    let mut bytes = 0;
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        if !entry.file_type()?.is_symlink() {
            bytes += package_bytes(&entry.path())?;
        }
    }
    Ok(bytes)
}

pub fn run(
    options: &Options,
    default_profile: &str,
    version: &str,
    conditions: Value,
    package: Option<PathBuf>,
    mut measure: impl FnMut(&Plan, &mut Value) -> Result<Vec<Round>>,
) -> Result<()> {
    let profile = validate_profile(options.profile.as_deref().unwrap_or(default_profile))?;
    let store = PerfStore::default_root();
    let commit = git_commit().unwrap_or_else(|_| "unknown".into());
    let time = now_timestamp();
    let mut current = Report::new();
    for scene in selected_scenes(Suite::Core, &options.only) {
        check_interrupted()?;
        ensure!(
            scene.spec().worker_scenario.is_none(),
            "移动端暂不支持扩展场景：{}",
            scene.spec().name
        );
        let name = scene.to_possible_value().context("无效场景")?.get_name().to_owned();
        let mut conditions = conditions.clone();
        let rounds = if scene == Scene::Package {
            if package.is_none() && options.only.is_empty() {
                continue;
            }
            let path = package.as_deref().context("缺少安装包")?;
            let bytes = package_bytes(path)?;
            ensure!(bytes > 0, "安装包为空");
            let mut round = Round::default();
            round.add("Installer MB", metrics::megabytes(bytes));
            vec![round]
        } else {
            let idle = scene == Scene::Idle;
            let warmup = options.warmup.unwrap_or(if idle { 10. } else { 5. });
            let sample_seconds = options.sample_seconds.unwrap_or(if idle { 20. } else { 15. });
            if matches!(scene, Scene::Idle | Scene::Hd | Scene::Uhd) {
                conditions["warmup_s"] = json!(warmup);
                conditions["sample_s"] = json!(sample_seconds);
            }
            let video = if let Some(size) = scene.spec().fixture_size {
                fs::create_dir_all(&store.root)?;
                let server = media::serve(&store.root, size)?;
                conditions["sha256"] = json!(sha256_file(&store.root.join(format!("{size}.mp4")))?);
                conditions["video"] = json!(format!("{size} 30fps AVC"));
                Some(server)
            } else {
                None
            };
            let runs = options
                .runs
                .unwrap_or(if matches!(scene, Scene::Startup | Scene::Opening) {
                    5
                } else {
                    3
                });
            let plan = Plan { scene, runs, video, warmup, sample_seconds };
            let rounds = measure(&plan, &mut conditions).with_context(|| name.clone())?;
            ensure!(rounds.len() == runs as usize, "未完成全部采样轮次");
            rounds
        };
        current.insert(
            name,
            Record {
                version: version.into(),
                commit: commit.clone(),
                time: time.clone(),
                conditions,
                rounds,
            },
        );
    }
    validate_report(&current)?;
    let path = options.out.clone().unwrap_or_else(|| store.latest_path(profile));
    if path == Path::new("-") {
        serde_json::to_writer_pretty(std::io::stdout().lock(), &current)?;
        println!();
    } else {
        save(&path, &current)?;
        println!("已保存 {profile} · {}", path.display());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::report::perf::run_import;

    #[test]
    fn mobile_report_imports_into_existing_store() -> Result<()> {
        let temp = tempfile::tempdir()?;
        let out = temp.path().join("report.json");
        let app = temp.path().join("Example.app");
        fs::create_dir(&app)?;
        fs::write(app.join("app"), [0; 256])?;
        let options = Options {
            only: vec![Scene::Package, Scene::Idle],
            out: Some(out.clone()),
            ..Default::default()
        };
        run(
            &options,
            "ios-sim",
            "1",
            json!({"runtime":"ios-simulator"}),
            Some(app),
            |plan, _| {
                assert_eq!(plan.scene, Scene::Idle);
                assert_eq!(plan.runs, 3);
                Ok((0..plan.runs)
                    .map(|_| {
                        let mut round = Round::default();
                        round.add("CPU %", 17.);
                        round
                    })
                    .collect())
            },
        )?;
        let store = PerfStore::new(temp.path(), false);
        run_import(&store, &out, "ios-sim", true)?;
        let report = store.load_baseline("ios-sim")?;
        assert_eq!(report["package"].rounds[0].values["Installer MB"], 0.000256);
        assert_eq!(report["idle"].conditions["sample_s"], 20.);
        Ok(())
    }
}
