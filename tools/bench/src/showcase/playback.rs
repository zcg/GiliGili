use crate::{
    core::{DanmakuState, TargetName, Video},
    platform::{
        check_interrupted,
        macos::{Session, capture, chrome, geometry::WindowSize, observation::confirm},
    },
};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::{
    thread,
    time::{Duration, Instant},
};

const PAGE_POLL: Duration = Duration::from_millis(250);

pub fn validate_options(targets: &[TargetName]) -> Result<()> {
    use TargetName::*;
    ensure!(
        targets
            .iter()
            .all(|name| matches!(name, Chrome | Giligili | Bilibili | Piliplus)),
        "在线播放测试支持 Chrome、GiliGili、哔哩哔哩和 PiliPlus"
    );
    Ok(())
}

struct PublicVideo {
    title: String,
    duration: f64,
}

#[derive(Deserialize)]
struct Reply {
    code: i64,
    data: Option<Detail>,
}

#[derive(Deserialize)]
struct Detail {
    title: String,
    duration: f64,
    pages: Option<Vec<Part>>,
}

#[derive(Deserialize)]
struct Part {
    page: u32,
    duration: f64,
}

impl Reply {
    fn select(self, part: u32) -> Result<PublicVideo> {
        ensure!(self.code == 0, "public video request failed (code {})", self.code);
        let video = self.data.context("missing public video data")?;
        ensure!(!video.title.trim().is_empty(), "empty public video title");
        let pages = video.pages.unwrap_or_default();
        let duration = if pages.is_empty() && part == 1 {
            video.duration
        } else {
            pages
                .iter()
                .find(|p| p.page == part)
                .context("missing requested video part")?
                .duration
        };
        ensure!(duration.is_finite() && duration > 0.0, "invalid public video duration");
        Ok(PublicVideo { title: video.title, duration })
    }
}

fn public_video(video: &Video) -> Result<PublicVideo> {
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(7))
        .build()?;
    client
        .get("https://api.bilibili.com/x/web-interface/view")
        .query(&[("bvid", video.bvid())])
        .send()?
        .error_for_status()?
        .json::<Reply>()?
        .select(video.part_number())
}

fn wait_for_playback(
    browser: &mut chrome::Browser,
    page: &chrome::Page,
    automatic: bool,
    timeout: Duration,
) -> Result<chrome::VideoState> {
    let deadline = Instant::now() + timeout;
    let mut previous = None;
    loop {
        check_interrupted()?;
        if let Some(video) = browser.video_state(page, automatic)? {
            if !video.paused && previous.is_some_and(|previous| video.time - previous >= 0.45) {
                return Ok(video);
            }
            if video.paused || previous.is_none_or(|previous| video.time < previous) {
                previous = Some(video.time);
            }
        }
        ensure!(
            Instant::now() < deadline,
            "no sustained player playback within {}s",
            timeout.as_secs()
        );
        thread::sleep(PAGE_POLL);
    }
}

struct NativeClock {
    pid: i32,
    window: u32,
    target: TargetName,
    duration: Option<f64>,
}

impl NativeClock {
    fn wait(&self, automatic: bool, timeout: Duration) -> Result<()> {
        let start = Instant::now();
        let deadline = start + timeout;
        let mut previous: Option<(f64, Instant)> = None;
        let mut attempted = false;
        loop {
            check_interrupted()?;
            if let Some(position) = self.position()? {
                let now = Instant::now();
                if previous.is_some_and(|(before, observed)| {
                    position > before
                        && (self.target != TargetName::Piliplus
                            || position - before <= (now - observed).as_secs_f64() + 1.0)
                }) {
                    return Ok(());
                }
                previous = Some((position, now));
            }
            if self.target == TargetName::Giligili
                && (self.duration.is_none() || start.elapsed() >= Duration::from_secs(4))
                && capture::moving(self.pid, self.window)?
            {
                return Ok(());
            }
            if automatic && !attempted && start.elapsed() >= Duration::from_secs(3) {
                attempted = capture::start_playback(self.pid, self.target)?;
            }
            ensure!(
                Instant::now() < deadline,
                "no advancing native player clock within {}s; use --guided if playback needs interaction",
                timeout.as_secs()
            );
            thread::sleep(Duration::from_millis(500));
        }
    }

    fn position(&self) -> Result<Option<f64>> {
        capture::position(self.pid, self.window, self.target, self.duration)
    }

    fn reacquire(&self) -> Result<f64> {
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            check_interrupted()?;
            if let Some(seconds) = self.position()? {
                return Ok(seconds);
            }
            thread::sleep(PAGE_POLL);
        }
        anyhow::bail!("native playback clock disappeared during sampling")
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Load {
    Daily,
    FourK,
    Dense,
}

impl Load {
    pub fn label(self) -> &'static str {
        match self {
            Self::Daily => "1080p",
            Self::FourK => "4K",
            Self::Dense => "密集弹幕（人工确认）",
        }
    }

    fn matches(self, width: u32, height: u32) -> bool {
        let (long, short) = (width.max(height), width.min(height));
        match self {
            Self::Daily => short == 1080 && long <= 1920,
            Self::FourK => short == 2160 && long <= 4096,
            Self::Dense => short > 0,
        }
    }

    fn validate(self, width: u32, height: u32) -> Result<()> {
        ensure!(
            self.matches(width, height),
            "要求 {}，实际解码 {width}×{height}，请用 --guided 手动选择画质",
            self.label()
        );
        Ok(())
    }
}

pub struct Playback {
    pub video: Video,
    pub load: Load,
    pub guided: bool,
    pub require_avc: bool,
}

pub struct Player {
    require_avc: bool,
    clock: NativeClock,
    page: Option<chrome::Page>,
    load: Load,
}

impl Playback {
    pub fn prepare(&self, session: &mut Session, pid: i32) -> Result<Player> {
        let target = session.target.name;
        let url = self.video.web_url();
        let duration = if target == TargetName::Giligili {
            public_video(&self.video).ok().map(|info| info.duration)
        } else {
            None
        };
        if self.guided {
            let codec = if self.require_avc { " H.264（AVC）" } else { "" };
            eprintln!(
                "请在 {target} 播放 {url}，确认 {}{codec} 正在播放后按回车。",
                self.load.label()
            );
            confirm()?;
        } else if target == TargetName::Bilibili {
            let title = &public_video(&self.video)?.title;
            let browser = session.devtools.as_mut().context("无法连接官方播放器")?;
            if browser.open_desktop_video(self.video.bvid(), title).is_err() {
                capture::open_bvid(pid, self.video.bvid(), title)?;
            }
        } else if target == TargetName::Piliplus {
            capture::open_piliplus(pid, self.video.web_url())?;
        }
        let timeout = Duration::from_secs(45);
        let page = if let Some(browser) = session.devtools.as_mut() {
            let page = if target == TargetName::Chrome {
                browser.page(&url)?
            } else {
                browser.active_player_page()?
            };
            if self.require_avc {
                browser.watch_codec(&page)?;
            }
            let video = wait_for_playback(browser, &page, !self.guided, timeout)?;
            if !self.guided && !self.load.matches(video.width, video.height) {
                let code = match self.load {
                    Load::Daily => 80,
                    Load::FourK => 120,
                    Load::Dense => anyhow::bail!("请确认密集弹幕"),
                };
                ensure!(
                    browser.select_quality(&page, code)?,
                    "无法选择 {}，请检查登录状态或用 --guided 手动选择",
                    self.load.label()
                );
            }
            Some(page)
        } else {
            None
        };
        let window = capture::align(pid, WindowSize::DEFAULT.bounds())?;
        let clock = NativeClock { pid, window, target, duration };
        if page.is_none() {
            clock.wait(!self.guided, timeout)?;
        }
        Ok(Player {
            clock,
            page,
            load: self.load,
            require_avc: self.require_avc,
        })
    }
}

pub struct Progress {
    position: f64,
    at: Instant,
}

impl Progress {
    pub fn verify(&self, end: Self) -> Result<()> {
        let elapsed = end.at.duration_since(self.at).as_secs_f64();
        let advanced = end.position - self.position;
        ensure!(
            advanced > 0.0 && advanced >= elapsed * 0.85 - 1.0 && advanced <= elapsed * 1.15 + 1.0,
            "采样期间播放进度异常（{elapsed:.1} 秒内前进 {advanced:.1} 秒）"
        );
        Ok(())
    }
}

impl Player {
    fn danmaku(&self, session: &mut Session, desired: Option<DanmakuState>) -> Result<DanmakuState> {
        let state = if let Some(page) = &self.page {
            let browser = session.devtools.as_mut().context("播放器连接已断开")?;
            browser.danmaku(page, desired)?
        } else {
            let enabled = desired.map(|s| s == DanmakuState::On);
            if capture::danmaku(self.clock.pid, self.clock.window, self.clock.target, enabled)? {
                DanmakuState::On
            } else {
                DanmakuState::Off
            }
        };
        ensure!(desired.is_none_or(|wanted| state == wanted), "弹幕开关未切换到指定状态");
        Ok(state)
    }

    pub fn measure<T>(
        &self,
        session: &mut Session,
        sample: impl FnOnce(&mut Session) -> Result<T>,
    ) -> Result<T> {
        if self.load == Load::Dense {
            return sample(session);
        }
        let initial = self.danmaku(session, None)?;
        if initial == DanmakuState::Off {
            return sample(session);
        }
        let result = self
            .danmaku(session, Some(DanmakuState::Off))
            .and_then(|_| sample(session));
        if let Err(error) = self.danmaku(session, Some(initial)) {
            let message = format!("恢复 {} 弹幕开关失败", self.clock.target);
            return match result {
                Ok(_) => Err(error.context(message)),
                Err(sample_error) => Err(sample_error.context(format!("{message}，{error:#}"))),
            };
        }
        result
    }

    fn web(&self, session: &mut Session, page: &chrome::Page) -> Result<chrome::VideoState> {
        let video = session
            .devtools
            .as_mut()
            .context("播放器连接已断开")?
            .video_state(page, false)?
            .context("未检测到播放器")?;
        ensure!(!video.paused && !video.seeking, "播放暂停或正在跳转");
        self.load.validate(video.width, video.height)?;
        if self.require_avc {
            let codec = session
                .devtools
                .as_ref()
                .and_then(|b| b.video_codec.as_deref())
                .context("无法读取播放器视频编码")?;
            ensure!(codec == "h264", "实际编码为 {codec}，请将播放策略调整为 AVC");
        }
        Ok(video)
    }

    pub fn check(&self, session: &mut Session) -> Result<()> {
        if let Some(page) = &self.page {
            self.web(session, page)?;
        }
        Ok(())
    }

    pub fn progress(&self, session: &mut Session) -> Result<Progress> {
        if self.load != Load::Dense {
            ensure!(self.danmaku(session, None)? == DanmakuState::Off, "播放期间弹幕未关闭");
        }
        let clock = &self.clock;
        let position = if let Some(page) = &self.page {
            self.web(session, page)?.time
        } else {
            let (width, height) =
                capture::dimensions(clock.pid, clock.window, clock.target, self.require_avc)?;
            self.load.validate(width, height)?;
            clock.reacquire()?
        };
        Ok(Progress { position, at: Instant::now() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supports_piliplus_without_chrome_login_options() -> Result<()> {
        use TargetName::*;
        validate_options(&[Giligili, Piliplus])?;
        assert!(validate_options(&[Piliplus, Safari]).is_err());
        Ok(())
    }

    #[test]
    fn selects_by_page_and_never_substitutes_total_duration_for_missing_parts() -> Result<()> {
        let detail = || {
            serde_json::from_str::<Reply>(
                r#"{"code":0,"data":{"title":"video","duration":30,"pages":[{"page":2,"duration":12}]}}"#,
            )
        };
        assert_eq!(detail()?.select(2)?.duration, 12.0);
        assert!(detail()?.select(1).is_err());
        let single =
            || serde_json::from_str::<Reply>(r#"{"code":0,"data":{"title":"video","duration":30}}"#);
        assert_eq!(single()?.select(1)?.duration, 30.0);
        assert!(single()?.select(2).is_err());
        Ok(())
    }

    #[test]
    fn actual_resolution_must_match_the_requested_load() {
        assert!(Load::Daily.matches(1920, 1080));
        assert!(Load::Daily.matches(1080, 1920));
        assert!(!Load::Daily.matches(1280, 720));
        assert!(!Load::Daily.matches(3840, 2160));
        assert!(!Load::Daily.matches(2560, 1440));
        assert!(Load::FourK.matches(3840, 2160));
        assert!(!Load::FourK.matches(1920, 1080));
        assert!(!Load::FourK.matches(7680, 4320));
        assert!(Load::Dense.matches(1920, 1080));
        assert!(!Load::Dense.matches(0, 0));
    }

    #[test]
    fn rejects_stalls_and_seeks_during_sampling() {
        let before = Progress { position: 12.0, at: Instant::now() };
        let after = |position| Progress { position, at: before.at + Duration::from_secs(30) };
        assert!(before.verify(after(42.0)).is_ok());
        assert!(before.verify(after(12.0)).is_err());
        assert!(before.verify(after(80.0)).is_err());
    }
}
