use super::parse;
use crate::core::process;
use anyhow::{Context, Result, ensure, bail};
use clap::Args;
use serde_json::{json, Value};
use std::{
    cell::{RefCell, OnceCell},
    collections::BTreeMap,
    env,
    path::PathBuf,
    process::Command,
    time::{Duration, Instant},
};

pub const PACKAGE: &str = "io.github.giligili";
pub const ACTIVITY: &str = "io.github.giligili/com.longbridge.nsh.MainActivity";
pub const BILIBILI_PACKAGE: &str = "tv.danmaku.bili";
const MAX_OUTPUT: usize = 4 * 1024 * 1024;

#[derive(Clone, Debug)]
pub struct AndroidApp {
    pub package: String,
    pub version: String,
    pub uid: u32,
    pub launcher_activity: String,
    pub view_activity: Option<String>,
    pub apk_bytes: Option<u64>,
}

pub fn valid_package(package: &str) -> bool {
    !package.is_empty()
        && package.len() <= 128
        && package.contains('.')
        && package
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_'))
}

pub fn valid_component(component: &str) -> bool {
    let Some((pkg, cls)) = component.split_once('/') else {
        return false;
    };
    valid_package(pkg)
        && !cls.is_empty()
        && cls.len() <= 192
        && cls
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'$'))
}

pub fn allowed_showcase_url(url: &str) -> bool {
    if allowed_url(url) {
        return true;
    }
    let Some(bvid) = url.strip_prefix("bilibili://video/") else {
        return false;
    };
    bvid.len() == 12
        && bvid[..2].eq_ignore_ascii_case("BV")
        && bvid[2..].bytes().all(|b| b.is_ascii_alphanumeric())
}

#[derive(Args)]
pub struct Target {
    #[arg(
        long,
        conflicts_with = "ace3",
        help = "GiliGili 模拟器序列号，例如 emulator-5588"
    )]
    pub serial: Option<String>,
    #[arg(long, help = "通过 USB 连接的 Ace 3（PJE110）")]
    pub ace3: bool,
    #[arg(long)]
    pub adb_port: Option<u16>,
}

#[derive(Default)]
struct Stats {
    calls: u64,
    elapsed: Duration,
    failures: BTreeMap<&'static str, u64>,
}

pub struct Device {
    pub(super) adb: PathBuf,
    port: u16,
    serial: Option<String>,
    resolved_serial: OnceCell<Option<String>>,
    label: OnceCell<String>,
    stats: RefCell<Stats>,
    cleanup: bool,
}

fn digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

pub fn valid_serial(s: &str) -> bool {
    s.strip_prefix("emulator-").is_some_and(digits)
}

pub(crate) fn allowed_url(url: &str) -> bool {
    let Some(url) = url.strip_prefix("https://").filter(|_| url.len() <= 2048) else {
        return false;
    };
    let (host, path) = url.split_once('/').unwrap_or((url, ""));
    matches!(
        host.to_ascii_lowercase().as_str(),
        "bilibili.com"
            | "www.bilibili.com"
            | "m.bilibili.com"
            | "t.bilibili.com"
            | "space.bilibili.com"
            | "live.bilibili.com"
            | "b23.tv"
            | "bili22.cn"
            | "bili23.cn"
            | "bili33.cn"
            | "bili2233.cn"
    ) && path
        .bytes()
        .all(|c| c.is_ascii_alphanumeric() || b"._~/%-".contains(&c))
}

impl Device {
    pub fn new(target: &Target) -> Result<Self> {
        ensure!(
            matches!((&target.serial, target.ace3), (None, true))
                || (!target.ace3 && target.serial.as_deref().is_some_and(valid_serial)),
            "必须指定 --serial emulator-数字 或 --ace3"
        );
        let port = match target.adb_port {
            Some(p) => p,
            None => match env::var("GILIGILI_ADB_PORT") {
                Ok(p) => p.parse().context("无效的 ADB 端口")?,
                Err(_) if target.ace3 => 5037,
                Err(_) => 5097,
            },
        };
        ensure!(port > 0, "无效的 ADB 端口");
        let adb = PathBuf::from("outputs/mobile/toolchains/sdk/platform-tools/adb");
        Ok(Self {
            adb: if adb.is_file() { adb } else { "adb".into() },
            port,
            serial: target.serial.clone(),
            resolved_serial: OnceCell::new(),
            label: OnceCell::new(),
            stats: RefCell::default(),
            cleanup: false,
        })
    }

    fn base_command(&self) -> Command {
        let mut cmd = Command::new(&self.adb);
        cmd.arg("-P").arg(self.port.to_string()).env_remove("ADB_SERVER_SOCKET");
        cmd
    }

    fn resolve_ace3_serial(&self) -> Option<String> {
        if let Some(existing) = self.resolved_serial.get() {
            return existing.clone();
        }
        if self.serial.is_some() {
            return None;
        }
        let usb = process::capture(
            self.base_command().args(["-d", "get-state"]),
            Duration::from_secs(3),
            1024,
        );
        if usb.is_ok_and(|bytes| String::from_utf8_lossy(&bytes).trim() == "device") {
            let _ = self.resolved_serial.set(None);
            return None;
        }
        let found = process::capture(
            self.base_command().args(["devices", "-l"]),
            Duration::from_secs(5),
            64 * 1024,
        )
        .ok()
        .and_then(|bytes| {
            let text = String::from_utf8_lossy(&bytes);
            let mut matches = text.lines().filter_map(|line| {
                let mut parts = line.split_whitespace();
                let serial = parts.next()?;
                let state = parts.next()?;
                if state != "device" {
                    return None;
                }
                parts.any(|token| token == "model:PJE110").then(|| serial.to_owned())
            });
            let first = matches.next()?;
            matches.next().is_none().then_some(first)
        });
        if let Some(serial) = found {
            let _ = self.resolved_serial.set(Some(serial.clone()));
            Some(serial)
        } else {
            None
        }
    }

    pub fn command(&self) -> Command {
        let mut cmd = self.base_command();
        if let Some(serial) = &self.serial {
            let runtime = std::path::absolute("outputs/mobile/runtime")
                .unwrap_or_else(|_| "outputs/mobile/runtime".into());
            cmd.args(["-s", serial])
                .env("HOME", runtime.join("home"))
                .env("ANDROID_USER_HOME", runtime.join("android"));
        } else if let Some(Some(serial)) = self.resolved_serial.get() {
            cmd.args(["-s", serial]);
        } else {
            cmd.arg("-d");
        }
        cmd
    }

    pub(super) fn clone_transport(&self) -> Self {
        Self {
            adb: self.adb.clone(),
            port: self.port,
            serial: self.serial.clone(),
            resolved_serial: self.resolved_serial.clone(),
            label: self.label.clone(),
            stats: RefCell::default(),
            cleanup: false,
        }
    }

    pub fn cleanup_mode(&mut self) {
        self.cleanup = true;
    }

    pub fn collector(&self) -> Value {
        let stats = self.stats.borrow();
        json!({"adb_calls":stats.calls,"adb_command_seconds":stats.elapsed.as_secs_f64(),
        "failures":stats.failures,"output_limit_bytes":MAX_OUTPUT})
    }

    fn execute(&self, args: &[&str]) -> Result<String> {
        let start = Instant::now();
        let capture = if self.cleanup || args.starts_with(&["reverse", "--remove"]) {
            process::capture_cleanup
        } else {
            process::capture
        };
        let output = capture(self.command().args(args), Duration::from_secs(15), MAX_OUTPUT);
        let mut stats = self.stats.borrow_mut();
        stats.calls += 1;
        stats.elapsed += start.elapsed();
        match output {
            Ok(bytes) => Ok(String::from_utf8_lossy(&bytes).into_owned()),
            Err(error) => {
                let status = match error.to_string().as_str() {
                    "output_limit" => "output_limit",
                    "timeout" => "timeout",
                    "nonzero" => "denied_or_unavailable",
                    "interrupted" => "interrupted",
                    _ => "command_failed",
                };
                *stats.failures.entry(status).or_default() += 1;
                bail!("ADB 调用失败 ({status})")
            }
        }
    }

    pub fn capture(&self, args: &[&str]) -> Result<String> {
        let allowed = match args {
            ["shell", "dumpsys window | grep -F mCurrentFocus="]
            | ["exec-out", "uiautomator", "dump", "/dev/tty"] => true,
            ["shell", "input", "keyevent", keys @ ..] => {
                (1..=30).contains(&keys.len())
                    && keys
                        .iter()
                        .all(|k| matches!(*k, "3" | "4" | "21" | "126" | "127" | "224"))
            }
            ["shell", "input", "tap", x, y] => [x, y]
                .iter()
                .all(|v| digits(v) && v.parse::<u16>().is_ok_and(|n| n <= 16384)),
            ["shell", "input", "swipe", x1, y1, x2, y2, ms] => {
                [x1, y1, x2, y2]
                    .iter()
                    .all(|v| digits(v) && v.parse::<u16>().is_ok_and(|n| n <= 16384))
                    && digits(ms)
                    && ms.parse::<u16>().is_ok_and(|n| (50..=5000).contains(&n))
            }
            ["shell", "dumpsys", "gfxinfo", PACKAGE, "reset"] => true,
            ["shell", "wm", "size"] => true,
            ["shell", line] => line
                .strip_prefix("read now idle < /proc/uptime && echo $now && cat /proc/")
                .and_then(|s| s.strip_suffix("/stat"))
                .is_some_and(digits),
            _ => false,
        };
        ensure!(allowed, "拒绝未列入许可范围的设备操作");
        self.execute(args)
    }

    pub fn read(&self, args: &[&str]) -> String {
        match args {
            ["shell", "getprop", "ro.build.version.sdk"]
            | ["shell", "wm", "size"]
            | ["shell", "getconf", "CLK_TCK" | "_NPROCESSORS_ONLN"]
            | ["shell", "pidof", PACKAGE]
            | ["shell", "cat", "/proc/uptime"]
            | ["shell", "dumpsys", "gfxinfo", PACKAGE, "framestats"]
            | ["shell", "dumpsys", "meminfo" | "package", PACKAGE]
            | ["shell", "dumpsys", "meminfo", "--local", PACKAGE]
            | ["shell", "dumpsys", "cpuinfo" | "thermalservice" | "display" | "power"]
            | ["shell", "dumpsys", "SurfaceFlinger", "--latency"]
            | ["shell", "dumpsys", "activity", "activities", PACKAGE] => {
                self.execute(args).unwrap_or_default()
            }
            _ => String::new(),
        }
    }

    pub fn verify(&self) -> Result<String> {
        if self.serial.is_none() {
            let _ = self.resolve_ace3_serial();
        }
        ensure!(self.execute(&["get-state"])?.trim() == "device", "Android 设备未就绪");
        let label = if self.serial.is_some() {
            let output = self.execute(&["emu", "avd", "name"])?;
            let mut lines = output.lines().map(str::trim);
            let name = lines.next().unwrap_or_default();
            ensure!(
                matches!(name, "GiliGiliPhone" | "GiliGiliTablet" | "GiliGiliTV")
                    && lines.all(|v| matches!(v, "" | "OK")),
                "非 GiliGili 模拟器"
            );
            name.to_owned()
        } else {
            ensure!(
                self.execute(&["shell", "getprop", "ro.product.model"])?.trim() == "PJE110",
                "非指定测试设备"
            );
            "PJE110".to_owned()
        };
        ensure!(*self.label.get_or_init(|| label.clone()) == label, "测试期间设备发生变化");
        Ok(label)
    }

    pub fn pid(&self) -> Option<u32> {
        self.read(&["shell", "pidof", PACKAGE])
            .trim()
            .parse()
            .ok()
            .filter(|&pid| pid > 0)
    }
    pub fn tick_hz(&self) -> Option<u64> {
        self.read(&["shell", "getconf", "CLK_TCK"])
            .trim()
            .parse()
            .ok()
            .filter(|&hz| hz > 0)
    }
    pub(super) fn process(&self, pid: u32) -> Option<(u64, u64)> {
        parse::parse_proc(&self.execute(&["shell", "cat", &format!("/proc/{pid}/stat")]).ok()?)
    }
    pub(super) fn top(&self, pid: u32) -> Option<f64> {
        parse::top(
            &self
                .execute(&["shell", "top", "-b", "-n", "1", "-p", &pid.to_string()])
                .ok()?,
            pid,
        )
    }
    pub(super) fn state(&self, exists: bool) -> Value {
        parse::state(
            &self.read(&["shell", "dumpsys", "power"]),
            &self.read(&["shell", "dumpsys", "activity", "activities", PACKAGE]),
            exists,
        )
    }
    pub fn refresh(&self) -> Value {
        let sf = self.read(&["shell", "dumpsys", "SurfaceFlinger", "--latency"]);
        let refresh = parse::parse_refresh(&sf, "");
        if refresh["hz"].is_null() {
            parse::parse_refresh(&sf, &self.read(&["shell", "dumpsys", "display"]))
        } else {
            refresh
        }
    }
    pub fn thermal(&self) -> Value {
        parse::parse_thermal(&self.read(&["shell", "dumpsys", "thermalservice"]))
    }

    pub fn wake_screen(&self) -> Result<()> {
        self.capture(&["shell", "input", "keyevent", "224"])?;
        Ok(())
    }

    pub fn resolve_app(&self, package: &str) -> Result<AndroidApp> {
        ensure!(valid_package(package), "无效的 Android 包名：{package}");
        self.verify()?;
        let dump = self.execute(&["shell", "dumpsys", "package", package])?;
        let version = parse::parse_any_version(&dump)
            .with_context(|| format!("未在设备上找到已安装应用 {package}"))?;
        let uid =
            parse::parse_app_uid(&dump).with_context(|| format!("无法读取 {package} 的应用 UID"))?;
        let launcher_raw =
            self.execute(&["shell", "cmd", "package", "resolve-activity", "--brief", package])?;
        let launcher_activity = parse::parse_resolved_component(&launcher_raw)
            .with_context(|| format!("无法解析 {package} 的启动 Activity"))?;
        let probe_url = if package == PACKAGE {
            "https://www.bilibili.com/video/BV1GJ411x7h7"
        } else {
            "bilibili://video/BV1GJ411x7h7"
        };
        let view_activity = self
            .execute(&[
                "shell",
                "cmd",
                "package",
                "resolve-activity",
                "--brief",
                "-a",
                "android.intent.action.VIEW",
                "-d",
                probe_url,
                package,
            ])
            .ok()
            .and_then(|out| parse::parse_resolved_component(&out));
        let size_script = format!(
            "total=0; for f in $(pm path {package} | sed 's/^package://'); do s=$(stat -c %s \"$f\" 2>/dev/null || echo 0); total=$((total + s)); done; echo $total"
        );
        let apk_bytes = self
            .shell_script(&size_script, Duration::from_secs(15))
            .ok()
            .and_then(|s| s.trim().parse::<u64>().ok())
            .filter(|&bytes| bytes > 0);
        Ok(AndroidApp {
            package: package.to_owned(),
            version,
            uid,
            launcher_activity,
            view_activity,
            apk_bytes,
        })
    }

    pub fn app_pids(&self, package: &str) -> Result<Vec<(u32, String)>> {
        ensure!(valid_package(package), "无效的 Android 包名：{package}");
        let ps = self.execute(&["shell", "ps", "-A", "-o", "PID,NAME"])?;
        Ok(parse::parse_package_pids(&ps, package))
    }

    pub fn stop_app(&self, package: &str) -> Result<()> {
        ensure!(valid_package(package), "无效的 Android 包名：{package}");
        self.verify()?;
        self.execute(&["shell", "am", "force-stop", package])?;
        let deadline = Instant::now() + Duration::from_secs(4);
        while Instant::now() < deadline {
            if self.app_pids(package)?.is_empty() {
                return Ok(());
            }
            process::sleep(0.15)?;
        }
        ensure!(self.app_pids(package)?.is_empty(), "未能完全停止 {package}");
        Ok(())
    }

    pub fn start_app(&self, component: &str) -> Result<Value> {
        ensure!(valid_component(component), "无效的 Activity：{component}");
        self.verify()?;
        Ok(parse::start(&self.execute(&["shell", "am", "start", "-W", "-n", component])?))
    }

    pub fn start_app_view(&self, component: &str, url: &str) -> Result<()> {
        ensure!(valid_component(component), "无效的 Activity：{component}");
        ensure!(allowed_showcase_url(url), "拒绝非许可播放地址");
        self.verify()?;
        self.execute(&[
            "shell",
            "am",
            "start",
            "-W",
            "-n",
            component,
            "-a",
            "android.intent.action.VIEW",
            "-d",
            url,
        ])?;
        Ok(())
    }

    pub fn sample_app_tree(&self, package: &str) -> Result<parse::TreeSnapshot> {
        ensure!(valid_package(package), "无效的 Android 包名：{package}");
        let script = format!(
            "echo __UPTIME__; cat /proc/uptime; \
             echo __POWER__; dumpsys power | grep -E 'mWakefulness=|Display Power:'; \
             echo __FOCUS__; dumpsys window | grep -F mCurrentFocus=; \
             for p in $(ps -A -o PID,NAME | awk -v pkg='{package}' '$2 == pkg || index($2, pkg \":\") == 1 {{print $1}}'); do \
               echo \"__PROC__ $p\"; cat \"/proc/$p/stat\" 2>/dev/null; \
               echo \"__MEM__ $p\"; dumpsys meminfo --local \"$p\" 2>/dev/null; \
             done"
        );
        let raw = self.shell_script(&script, Duration::from_secs(15))?;
        Ok(parse::parse_tree_snapshot(&raw))
    }

    pub fn reset_app_gfxinfo(&self, package: &str) -> Result<()> {
        ensure!(valid_package(package), "无效的 Android 包名：{package}");
        self.verify()?;
        self.execute(&["shell", "dumpsys", "gfxinfo", package, "reset"])?;
        Ok(())
    }

    pub fn app_gfxinfo(&self, package: &str) -> Result<String> {
        ensure!(valid_package(package), "无效的 Android 包名：{package}");
        self.execute(&["shell", "dumpsys", "gfxinfo", package, "framestats"])
    }

    pub fn app_media_active(&self, package: &str, uid: u32) -> Result<bool> {
        ensure!(valid_package(package), "无效的 Android 包名：{package}");
        let session = self.execute(&["shell", "dumpsys", "media_session"]).unwrap_or_default();
        if parse::parse_media_session_playing(&session, package) {
            return Ok(true);
        }
        let audio = self.execute(&["shell", "dumpsys", "audio"]).unwrap_or_default();
        Ok(parse::parse_audio_playing(&audio, uid))
    }

    pub fn app_codec_metrics(&self, uid: u32) -> Result<Vec<parse::CodecMetric>> {
        let raw = self.execute(&["shell", "dumpsys", "media.metrics"])?;
        Ok(parse::parse_codec_metrics(&raw, uid))
    }

    pub fn device_hardware(&self) -> Result<parse::DeviceHardware> {
        let script = "\
            echo brand=$(getprop ro.product.brand); \
            echo model=$(getprop ro.product.model); \
            echo soc=$(getprop ro.soc.model); \
            echo release=$(getprop ro.build.version.release); \
            echo sdk=$(getprop ro.build.version.sdk); \
            awk '/^MemTotal:/ {print \"mem_kib=\"$2}' /proc/meminfo";
        let raw = self.shell_script(script, Duration::from_secs(10))?;
        Ok(parse::parse_device_hardware(&raw))
    }

    pub fn start(&self, recreate: bool) -> Result<Value> {
        self.verify()?;
        let mut args = vec!["shell", "am", "start", "-W", "-n", ACTIVITY];
        if recreate {
            args.extend(["-f", "0x10008000"]);
        }
        Ok(parse::start(&self.execute(&args)?))
    }

    pub(super) fn start_url(&self, url: &str) -> Result<()> {
        ensure!(allowed_url(url), "拒绝非许可播放地址");
        self.verify()?;
        self.execute(&[
            "shell",
            "am",
            "start",
            "-W",
            "-n",
            ACTIVITY,
            "-a",
            "android.intent.action.VIEW",
            "-d",
            url,
        ])?;
        Ok(())
    }

    pub fn stop(&self) -> Result<()> {
        self.verify()?;
        self.execute(&["shell", "am", "force-stop", PACKAGE])?;
        ensure!(self.pid().is_none(), "未能停止测试应用");
        Ok(())
    }

    pub fn reverse<T>(&self, port: u16, run: impl FnOnce() -> Result<T>) -> Result<T> {
        ensure!(port >= 1024, "无效的反向代理端口");
        self.verify()?;
        let spec = format!("tcp:{port}");
        self.execute(&["reverse", &spec, &spec])?;
        let value = run();
        self.execute(&["reverse", "--remove", &spec])?;
        value
    }

    pub fn logs(&self, pid: u32) -> String {
        self.execute(&[
            "logcat",
            "-d",
            "-b",
            "main",
            "-v",
            "epoch",
            "--pid",
            &pid.to_string(),
            "-t",
            "500",
            "GiliGiliMedia:I",
            "nsh:I",
            "*:S",
        ])
        .unwrap_or_default()
    }

    pub(super) fn push(&self, local: &std::path::Path, remote: &str) -> Result<()> {
        ensure!(remote.starts_with("/data/local/tmp/"), "仅允许写入 /data/local/tmp/");
        self.verify()?;
        let output = process::capture(
            self.command().arg("push").arg(local).arg(remote),
            Duration::from_secs(60),
            MAX_OUTPUT,
        )?;
        let _ = output;
        Ok(())
    }

    pub(super) fn pull(&self, remote: &str, local: &std::path::Path) -> Result<()> {
        ensure!(remote.starts_with("/data/local/tmp/"), "仅允许从 /data/local/tmp/ 拉取");
        self.verify()?;
        let output = process::capture(
            self.command().arg("pull").arg(remote).arg(local),
            Duration::from_secs(60),
            MAX_OUTPUT,
        )?;
        let _ = output;
        Ok(())
    }

    pub(super) fn shell_script(&self, script: &str, timeout: Duration) -> Result<String> {
        self.verify()?;
        let capture = if self.cleanup {
            process::capture_cleanup
        } else {
            process::capture
        };
        let bytes = capture(self.command().args(["shell", script]), timeout, MAX_OUTPUT)?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    pub(super) fn is_ace3(&self) -> bool {
        self.serial.is_none()
    }

    pub(super) fn launch_log(&self, pid: u32) -> String {
        self.execute(&[
            "logcat",
            "-d",
            "-b",
            "main",
            "-v",
            "raw",
            "--pid",
            &pid.to_string(),
            "-t",
            "2000",
            "GiliGiliLaunch:I",
            "*:S",
        ])
        .unwrap_or_default()
    }
}
