use super::*;
use crate::picker::{Choice, Picker};
use app_core::VideoCard;
use mobile_client::catalog::{
    engagement,
    feed::{self as feed_api, FeedbackReceipt, FeedbackTarget},
};
use nsh_core::element::{ClipboardWrite, set_clipboard_text};
use std::num::NonZeroU64;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Action {
    Author,
    NotInterested,
    FeedbackReason(usize),
    Hide,
    Queue,
    Listen,
    CopyLink,
    CopyBvid,
    Retry,
    Later(NonZeroU64),
    RemoveLater(NonZeroU64),
    DeleteCloudHistory,
    Login,
    Cancel,
    Confirm,
}

#[derive(Clone, Copy)]
struct Menu {
    owner: Owner,
    browser: Browser,
    picker: Picker,
    card: Stored<VideoCard>,
    source: Stored<Rc<Card>>,
    request: Task,
    options: Stored<Vec<Action>>,
    reasons: Stored<Vec<(String, FeedbackTarget)>>,
    confirm: Stored<Option<usize>>,
    busy: Stored<bool>,
    later: Stored<Option<Action>>,
    epoch: u64,
}

impl Browser {
    pub(super) fn options(self, i: usize) {
        if self.history.toggle(self, i) || self.favorites.toggle(self, i) {
            return;
        }
        if self.watch_later_batch.toggle(self, i) {
            return;
        }
        if self.cloud_history.toggle(self, i) {
            return;
        }
        if self
            .route
            .with_untracked(|r| matches!(r, Browse::History(_)))
        {
            self.ask_remove(i);
        } else if self.rows.with(|r| {
            r.items.get(i).is_some_and(|c| {
                matches!(c.target, Target::Online(_))
                    && !self
                        .dismissed
                        .with_untracked(|map| map.contains_key(&c.target.key()))
            })
        }) {
            self.focus.set(Focus::Card(i));
            self.sheet.set(Some(Sheet::Card(i)));
        }
    }

    pub(super) fn dismiss_recommendation(self, key: String, receipt: Option<FeedbackReceipt>) {
        self.dismissed.update(|map| {
            map.insert(key, receipt);
        });
    }

    pub(super) fn undo_dismiss(self, key: String) {
        let Some(receipt) = self.dismissed.with_untracked(|map| map.get(&key).cloned()) else {
            return;
        };
        let Some(receipt) = receipt else {
            self.dismissed.update(|map| {
                map.remove(&key);
            });
            self.notify("已恢复推荐");
            return;
        };
        let client = self.shell.client.get();
        let owner = self.shell.owner;
        self.undo_request.start(async move {
            let result = client
                .write(move |app| feed_api::undo_feedback(app, &receipt))
                .await;
            if !owner.is_live() {
                return;
            }
            match result {
                Ok(()) => {
                    self.dismissed.update(|map| {
                        map.remove(&key);
                    });
                    self.notify("已撤销反馈");
                }
                Err(error) => self.notify(error.to_string()),
            }
        });
    }

    pub(super) fn copy(self, value: String) {
        let result = set_clipboard_text(value);
        self.shell.owner.run(|| {
            spawn(async move {
                self.notify(match result.await {
                    ClipboardWrite::Written => "已复制",
                    ClipboardWrite::Requested => "已请求复制",
                    ClipboardWrite::Failed => "无法复制",
                });
            });
        });
    }

    pub(super) fn notify(self, message: impl Into<String>) {
        self.banner.set(Some(message.into()));
        self.banner_timeout.start(async move {
            timer(std::time::Duration::from_secs(2)).await;
            self.banner.set(None);
        });
    }
}

pub(super) fn page(b: Browser, index: usize) -> View {
    let item = b.rows.with(|r| r.items.get(index).cloned());
    let Some((source, card)) = item.and_then(|c| Some((c.clone(), c.preview()?))) else {
        return playlist::page(b, Some(index));
    };
    card_menu(b, source, card)
}

pub(super) fn card_menu(b: Browser, source: Rc<Card>, card: VideoCard) -> View {
    let panel = Menu {
        owner: Owner::current(),
        browser: b,
        picker: Picker::for_shell(b.shell),
        card: stored(card),
        source: stored(source),
        options: stored(Vec::new()),
        reasons: stored(Vec::new()),
        confirm: stored(None),
        request: Task::new(),
        busy: stored(false),
        later: stored(None),
        epoch: b.shell.identity_epoch.get_untracked(),
    };
    panel.load(0);
    on_back_press(move || {
        panel.back();
        true
    });
    b.shell.on_key(move |key| {
        b.shell.note_key_event(key);
        panel.picker.key(key, || panel.back(), |i| panel.select(i));
    });
    panel
        .picker
        .view(move || panel.back(), move |i| panel.select(i))
        .test_id("card-actions")
}

impl Menu {
    fn set(self, title: impl Into<String>, rows: Vec<(Action, Choice)>, focus: usize) {
        let (actions, entries) = rows.into_iter().unzip();
        self.options.replace(actions);
        self.picker.set(title, entries, Some(focus));
    }

    fn in_watch_later(self) -> bool {
        matches!(
            self.browser.sheet.get_untracked(),
            Some(Sheet::MineCard(mine::Rail::Later, _))
        ) || self.browser.route.with_untracked(library::watch_later)
    }

    fn load(self, focus: usize) {
        let shell = self.browser.shell;
        if !shell.secure_storage {
            return self.show(focus);
        }
        let watch_later = self.in_watch_later();
        self.busy.replace(true);
        self.picker.set(
            "视频操作",
            vec![Choice::new("正在读取账号…", "", false)],
            None,
        );
        shell.load(
            self.request,
            Priority::Interactive,
            engagement::interaction_account,
            move |result| {
                self.later.replace(Some(match result {
                    Ok(uid) if watch_later => Action::RemoveLater(uid),
                    Ok(uid) => Action::Later(uid),
                    Err(RequestError::SignIn(_)) => Action::Login,
                    Err(_) => Action::Retry,
                }));
                self.busy.replace(false);
                self.show(focus);
            },
        );
    }

    fn show(self, focus: usize) {
        let mut rows = Vec::new();
        let card = self.card.get();
        let watch_later = self.in_watch_later();
        let later_entry = self.later.get().map(|action| {
            let detail = match action {
                Action::Login => "请先登录主账号",
                Action::Retry => "重试读取账号",
                _ => "",
            };
            let title = if watch_later {
                "移出稍后再看"
            } else {
                "加入稍后再看"
            };
            (action, Choice::new(title, detail, false))
        });
        if watch_later && let Some(entry) = later_entry.clone() {
            rows.push(entry);
        }
        if self.browser.route.with_untracked(library::cloud_history)
            && self.source.with(|c| c.history_key.is_some())
        {
            rows.push((
                Action::DeleteCloudHistory,
                Choice::new("删除此条云端历史", "", false),
            ));
        }
        if card.owner_id.is_some() {
            rows.push((
                Action::Author,
                Choice::new("进入 UP 主空间", card.owner, false),
            ));
        }
        if !matches!(
            self.browser.sheet.get_untracked(),
            Some(Sheet::MineCard(..))
        ) {
            rows.push((Action::Queue, Choice::new("播放列表", "", false)));
        }
        if card.owner_id.is_some() && self.browser.route.with_untracked(Browse::filters_creators) {
            rows.push((Action::Hide, Choice::new("屏蔽这位 UP 主", "仅本机", false)));
        }
        if !self.browser.shell.policy_untracked().is_tv()
            && self.browser.route.with_untracked(Browse::tab) == Some(Home::Recommended)
            && !matches!(
                self.browser.sheet.get_untracked(),
                Some(Sheet::MineCard(..))
            )
        {
            let detail = if feed_api::card_feedback(&self.source.get())
                .app
                .is_some_and(|menu| !menu.reasons.is_empty())
            {
                "选择减少推荐原因"
            } else {
                "减少此类推荐"
            };
            rows.push((
                Action::NotInterested,
                Choice::new("不感兴趣", detail, false),
            ));
        }
        if self.browser.shell.online_audio {
            rows.push((Action::Listen, Choice::new("仅听音频", "", false)));
        }
        if !watch_later && let Some(entry) = later_entry {
            rows.push(entry);
        }
        let shell = self.browser.shell;
        if shell.clipboard && shell.policy_untracked().is_tablet() {
            rows.push((Action::CopyLink, Choice::new("复制链接", "", false)));
            rows.push((Action::CopyBvid, Choice::new("复制 BV 号", "", false)));
        }
        self.set(card.title, rows, focus);
    }

    fn back(self) {
        if let Some(i) = self.confirm.replace(None)
            && !self.busy.get()
        {
            self.show(i);
        } else {
            self.browser.sheet.set(None);
        }
    }

    fn select(self, i: usize) {
        if self.busy.get() {
            return;
        }
        let Some(action) = self.options.with(|v| v.get(i).copied()) else {
            return;
        };
        let b = self.browser;
        let card = self.card.get();
        match action {
            Action::Cancel => self.back(),
            Action::Retry => self.load(i),
            Action::Confirm => {
                if self.confirm.replace(None).is_some() {
                    self.hide();
                }
            }
            Action::Hide => {
                self.confirm.replace(Some(i));
                self.set(
                    format!("在本机屏蔽 {}？", card.owner),
                    vec![
                        (Action::Cancel, Choice::new("取消", "", false)),
                        (
                            Action::Confirm,
                            Choice::new("屏蔽", "首页、搜索及相关视频", false),
                        ),
                    ],
                    0,
                );
            }
            Action::NotInterested => self.choose_not_interested(i),
            Action::FeedbackReason(idx) => {
                if let Some((_, target)) = self.reasons.with(|list| list.get(idx).cloned()) {
                    self.submit_not_interested(Some(target));
                }
            }
            Action::Login => b.sheet.set(Some(Sheet::Account)),
            Action::Later(uid) => self.later(uid, false),
            Action::RemoveLater(uid) => self.later(uid, true),
            Action::DeleteCloudHistory => {
                if let Some(key) = self.source.with(|c| c.history_key.clone()) {
                    b.sheet.set(None);
                    b.cloud_history.delete_single(b, key);
                }
            }
            Action::CopyLink => {
                if let Target::Online(link) = self.source.with(|c| c.target.clone()) {
                    b.sheet.set(None);
                    b.copy(link.to_url().into());
                }
            }
            Action::CopyBvid => {
                b.sheet.set(None);
                b.copy(card.bvid.to_string());
            }
            Action::Listen => {
                let target = self.source.with(|c| c.target.clone());
                b.sheet.set(None);
                b.detail.listen(target);
            }
            Action::Author => {
                if let Some(uid) = card.owner_id {
                    b.sheet.set(None);
                    b.open(Target::Creator(uid.into()));
                }
            }
            Action::Queue => {
                let source = self.source.get();
                let index = b
                    .rows
                    .with(|rows| rows.items.iter().position(|item| Rc::ptr_eq(item, &source)));
                if let Some(index) = index {
                    b.offer_queue(Some(index));
                } else {
                    b.sheet.set(None);
                    b.notify("列表已更新，请重新选择");
                }
            }
        }
    }

    fn later(self, uid: NonZeroU64, remove: bool) {
        let shell = self.browser.shell;
        if shell.identity_epoch.get_untracked() != self.epoch {
            self.finish(Err(RequestError::Unavailable(
                "账号已切换，请重新选择".into(),
            )));
            return;
        }
        let (Target::Online(link), key) = self
            .source
            .with(|card| (card.target.clone(), card.target.key()))
        else {
            return;
        };
        self.busy.replace(true);
        let client = shell.client.get();
        self.request.start(async move {
            let result = client
                .write(move |app| {
                    if remove {
                        engagement::remove_watch_later(app, &link.id, uid)
                    } else {
                        engagement::add_watch_later(app, &link.id, uid)
                    }
                })
                .await;
            if shell.identity_epoch.get_untracked() != self.epoch {
                return;
            }
            if result.is_ok() {
                if remove {
                    self.browser.watch_later_removed(&key);
                } else {
                    self.browser.watch_later_changed();
                }
            }
            self.finish(result.map(|()| {
                if remove {
                    "已移出稍后再看"
                } else {
                    "已加入稍后再看"
                }
            }));
        });
    }
    fn choose_not_interested(self, menu_index: usize) {
        let meta = feed_api::card_feedback(&self.source.get());
        if let Some(app_menu) = meta.app
            && !app_menu.reasons.is_empty()
        {
            let entries: Vec<_> = app_menu
                .reasons
                .iter()
                .cloned()
                .map(|reason| {
                    let label = reason.label.clone();
                    (label, FeedbackTarget::App(app_menu.clone(), reason))
                })
                .collect();
            let rows: Vec<_> = entries
                .iter()
                .enumerate()
                .map(|(idx, (label, _))| {
                    (
                        Action::FeedbackReason(idx),
                        Choice::new(label.clone(), "", false),
                    )
                })
                .collect();
            self.reasons.replace(entries);
            self.confirm.replace(Some(menu_index));
            self.set("选择不感兴趣的原因", rows, 0);
            return;
        }
        self.submit_not_interested(meta.aid.map(FeedbackTarget::WebDislike));
    }

    fn submit_not_interested(self, target: Option<FeedbackTarget>) {
        let shell = self.browser.shell;
        if shell.identity_epoch.get_untracked() != self.epoch {
            self.finish(Err(RequestError::Unavailable(
                "账号已切换，请重新选择".into(),
            )));
            return;
        }
        let key = self.source.with(|card| card.target.key());
        let Some(target) = target else {
            self.browser.dismiss_recommendation(key, None);
            self.finish(Ok("已减少类似推荐"));
            return;
        };
        let allow_local_fallback = matches!(target, FeedbackTarget::WebDislike(_));
        self.busy.replace(true);
        let client = shell.client.get();
        self.request.start(async move {
            let result = client
                .write(move |app| feed_api::submit_feedback(app, &target))
                .await;
            if shell.identity_epoch.get_untracked() != self.epoch {
                return;
            }
            match result {
                Ok(receipt) => {
                    self.browser.dismiss_recommendation(key, Some(receipt));
                    self.finish(Ok("已减少类似推荐"));
                }
                Err(RequestError::SignIn(_)) if allow_local_fallback => {
                    self.browser.dismiss_recommendation(key, None);
                    self.finish(Ok("已减少类似推荐"));
                }
                Err(error) => self.finish(Err(error)),
            }
        });
    }

    fn hide(self) {
        let b = self.browser;
        let card = self.card.get();
        self.busy.replace(true);
        match card.owner_id {
            Some(uid) => {
                b.shell
                    .set_hidden(self.owner, uid, Some(card.owner), move |result| {
                        let message = if b.shell.family == crate::UiFamily::LargeScreen {
                            "已屏蔽，可在设置的用户黑名单中恢复"
                        } else {
                            "已屏蔽，可在首页推荐与过滤中恢复"
                        };
                        self.finish(result.map(|()| message));
                    });
            }
            _ => self.finish(Err(RequestError::Unavailable("请重新选择".into()))),
        }
    }

    fn finish(self, result: Result<&'static str, RequestError>) {
        let b = self.browser;
        b.sheet.set(None);
        match result {
            Ok(message) => b.notify(message),
            Err(e) => b.notify(e.to_string()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_core::{EventKind, EventPayload, PayloadValue, ROOT_ID, platform::Os};
    use nsh_engine::EngineConfig;
    use nsh_testing::{Headless, windowed_root};
    use serde_json::json;

    const LINK: &str = "https://www.bilibili.com/video/av170001?p=2&t=30.25";

    #[allow(clippy::unwrap_used)]
    #[component]
    fn Cards() -> impl IntoElement {
        crate::with_shell(|shell| {
            let b = browser(shell);
            let mut rows = super::super::tests::sample_page(1);
            rows.next = None;
            rows.items[0].title = "多分集视频的长标题".repeat(20);
            rows.items[0].target = Target::Online(catalog::direct(LINK).unwrap());
            b.display(rows.into(), Load::Open);
            on_host_event("giligili.key", move |key| {
                if b.sheet.get_untracked().is_none() {
                    b.key(key.as_str().unwrap());
                }
            });
            view()
                .size_full()
                .child(b.grid(false, false))
                .child(text(move || b.banner.get().unwrap_or_default()))
                .child(dynamic(move || match b.sheet.get()? {
                    Sheet::Card(i) => Some(untracked(|| page(b, i))),
                    _ => None,
                }))
        })
    }

    fn open_cards(
        tv: bool,
        width: u16,
        clipboard: bool,
        confirms: bool,
    ) -> Result<Headless, String> {
        let root = windowed_root::<Cards>()
            .app_id("io.github.giligili.cards")
            .capabilities_json(r#"{"clipboard":true,"host":["giligili.environment","giligili.getEnvironment","giligili.key","giligili.codecs"]}"#);
        let mut cfg = EngineConfig::new(root);
        cfg.environment.os = Os::Android;
        cfg.environment.clipboard_write_result = confirms;
        cfg.viewport = Size {
            width: px(1024.),
            height: px(640.),
        };
        let dir = crate::fixture_storage();
        cfg.support_dir = Some(dir.join("cards-runtime"));
        cfg.data_dir = Some(dir.join("cards-state"));
        cfg.host.send(
            "giligili.environment",
            json!({
                "tv":tv,"smallest_width_dp":width,"clipboard":clipboard,"secure_storage":false,
                "files":dir.join("files"),"cache":dir.join("cache")
            }),
        )?;
        cfg.host
            .handle("giligili.codecs", |call| call.resolve(json!(["video/avc"])));
        let mut ui = Headless::start(cfg).map_err(|err| err.to_string())?;
        ui.first_render()?;
        ui.wait_for("id:video-card-0")?;
        ui.long_press("id:video-card-0")?;
        ui.wait_for("text:播放列表")?;
        Ok(ui)
    }

    #[test]
    fn tablet_copy_preserves_position_and_receives_results_after_closing() -> Result<(), String> {
        let mut ui = open_cards(false, 800, true, true)?;
        ui.set_viewport(Size {
            width: px(390.),
            height: px(780.),
        })?;
        ui.press("text:复制链接")?;
        assert_eq!(ui.screen().clipboard(), Some(LINK));
        assert!(ui.screen().id("id:card-actions").is_err());
        let answer = |ui: &Headless, written| {
            ui.engine().control().dispatch_event(
                ROOT_ID,
                EventKind::ClipboardWrite,
                EventPayload::Map(vec![("written", PayloadValue::Bool(written))]),
            );
        };
        answer(&ui, true);
        ui.wait_for("text:已复制")?;
        ui.send_host_event("giligili.key", json!("menu"))?;
        ui.wait_for("id:card-actions")?;
        ui.set_viewport(Size {
            width: px(1024.),
            height: px(324.),
        })?;
        for key in ["pageDown", "ok"] {
            ui.send_host_event("giligili.key", json!(key))?;
        }
        assert_eq!(ui.screen().clipboard(), Some("BV17x411w7KC"));
        assert!(ui.screen().accessibility_state("id:video-card-0")?.selected);
        answer(&ui, false);
        ui.wait_for("text:无法复制")?;
        Ok(())
    }

    #[test]
    fn copy_requires_a_tablet_clipboard_and_reports_unconfirmed_requests() -> Result<(), String> {
        for (tv, width, clipboard) in [(true, 800, true), (false, 390, true), (false, 800, false)] {
            let ui = open_cards(tv, width, clipboard, false)?;
            assert!(!ui.shows("复制链接") && !ui.shows("复制 BV 号"));
        }
        let mut ui = open_cards(false, 800, true, false)?;
        ui.press("text:复制 BV 号")?;
        ui.wait_for("text:已请求复制")?;
        assert_eq!(ui.screen().clipboard(), Some("BV17x411w7KC"));
        Ok(())
    }

    #[allow(clippy::unwrap_used)]
    #[component]
    fn WatchLaterCards() -> impl IntoElement {
        crate::with_shell(|shell| {
            let b = browser(shell);
            let mut first = super::super::tests::sample_page(1).items.remove(0);
            let mut second = first.clone();
            first.title = "待看视频一".into();
            first.target = Target::Online(catalog::direct(LINK).unwrap());
            second.title = "待看视频二".into();
            second.target =
                Target::Online(catalog::direct("https://www.bilibili.com/video/av170002").unwrap());
            b.display(
                catalog::Page {
                    items: vec![first, second],
                    next: None,
                }
                .into(),
                Load::Open,
            );
            on_host_event("giligili.testWatchLaterRoute", move |value| {
                let route = if value.as_bool().unwrap_or(false) {
                    library::section(1)
                } else {
                    Browse::default()
                };
                b.route.set(route);
            });
            on_host_event("giligili.testRemoved", move |value| {
                let index = value.as_u64().unwrap_or(0) as usize;
                let key = b.rows.with(|r| r.items.get(index).map(|c| c.target.key()));
                if let Some(key) = key {
                    b.watch_later_removed(&key);
                }
            });
            view()
                .size_full()
                .child(b.grid(false, false))
                .child(text(move || {
                    format!("count:{} focus:{:?}", b.count.get(), b.focus.get())
                }))
                .child(text(move || b.banner.get().unwrap_or_default()))
                .child(dynamic(move || match b.sheet.get()? {
                    Sheet::Card(i) => Some(untracked(|| page(b, i))),
                    Sheet::Account => Some(
                        view()
                            .test_id("account-prompt")
                            .child(text("account-sheet"))
                            .on_press(move || b.sheet.set(None)),
                    ),
                    _ => None,
                }))
        })
    }

    fn open_watch_later(tv: bool, width: u16) -> Result<(tempfile::TempDir, Headless), String> {
        let private = tempfile::tempdir().map_err(|e| e.to_string())?;
        let dir = crate::fixture_storage();
        let root = windowed_root::<WatchLaterCards>()
            .app_id("io.github.giligili.watch-later")
            .capabilities_json(r#"{"host":["giligili.secure","giligili.environment","giligili.getEnvironment","giligili.key","giligili.codecs","giligili.testWatchLaterRoute","giligili.testRemoved"]}"#);
        let mut cfg = EngineConfig::new(root);
        cfg.environment.os = Os::Android;
        cfg.viewport = Size {
            width: px(f32::from(width)),
            height: px(640.),
        };
        cfg.support_dir = Some(private.path().join("runtime"));
        cfg.data_dir = Some(private.path().join("state"));
        cfg.host.send(
            "giligili.environment",
            json!({
                "tv": tv,
                "smallest_width_dp": width,
                "clipboard": false,
                "secure_storage": true,
                "files": dir.join("files"),
                "cache": dir.join("cache")
            }),
        )?;
        cfg.host
            .handle("giligili.secure", |call| call.resolve(json!(true)));
        cfg.host
            .handle("giligili.codecs", |call| call.resolve(json!(["video/avc"])));
        let mut ui = Headless::start(cfg).map_err(|err| err.to_string())?;
        ui.first_render()?;
        ui.wait_for("id:video-card-0")?;
        Ok((private, ui))
    }

    #[test]
    fn watch_later_touch_remove_and_card_menu_work_on_tablet_and_phone() -> Result<(), String> {
        for width in [800u16, 390] {
            let (_dir, mut ui) = open_watch_later(false, width)?;
            assert!(ui.screen().id("id:watch-later-remove-0").is_err());
            assert!(ui.screen().id("id:card-more-0").is_err());
            ui.long_press("id:video-card-0")?;
            ui.wait_for("text:加入稍后再看")?;
            assert!(!ui.shows("移出稍后再看"));
            ui.back()?;
            ui.wait_for_gone("id:card-actions", std::time::Duration::from_secs(2))?;

            ui.send_host_event("giligili.testWatchLaterRoute", json!(true))?;
            ui.wait_for("id:watch-later-remove-0")?;
            let remove_layout = ui
                .screen()
                .layout("id:watch-later-remove-0")?
                .ok_or("watch-later-remove-0")?;
            assert!(!remove_layout.hidden && !remove_layout.clipped);

            assert!(ui.screen().id("id:card-more-0").is_err());
            ui.long_press("id:video-card-0")?;
            ui.wait_for("text:移出稍后再看")?;
            assert!(!ui.shows("加入稍后再看"));
            ui.back()?;
            ui.wait_for_gone("id:card-actions", std::time::Duration::from_secs(2))?;

            ui.press("id:watch-later-remove-0")?;
            ui.wait_for("id:account-prompt")?;
            ui.press("id:account-prompt")?;
            ui.wait_for_gone("id:account-prompt", std::time::Duration::from_secs(2))?;

            ui.send_host_event("giligili.testRemoved", json!(0))?;
            ui.wait_for("text:count:1 focus:Card(0)")?;
            assert!(!ui.shows("待看视频一"));
            assert!(ui.shows("待看视频二"));

            ui.send_host_event("giligili.testRemoved", json!(0))?;
            ui.wait_for("text:count:0 focus:Filter(1)")?;
        }

        let (_dir, mut tv_ui) = open_watch_later(true, 1280)?;
        tv_ui.send_host_event("giligili.testWatchLaterRoute", json!(true))?;
        assert!(tv_ui.screen().id("id:watch-later-remove-0").is_err());
        tv_ui.long_press("id:video-card-0")?;
        tv_ui.wait_for("text:移出稍后再看")?;
        Ok(())
    }

    #[test]
    fn recommendation_dislike_offers_app_reasons_and_inline_undo_on_phone_and_tablet()
    -> Result<(), String> {
        use app_core::feed::{AppFeedback, FeedbackKind, FeedbackReason};

        let first_link = catalog::direct(LINK).ok_or("first link")?;
        let first_key = Target::Online(first_link).key();
        let aid = NonZeroU64::new(170001).ok_or("aid")?;
        let second_reason = NonZeroU64::new(2).ok_or("reason id")?;
        feed_api::remember_feedback(
            first_key,
            feed_api::CardFeedback {
                app: Some(AppFeedback {
                    goto: "av".into(),
                    id: aid,
                    reasons: vec![
                        FeedbackReason {
                            label: "不感兴趣".into(),
                            kind: FeedbackKind::Dislike,
                            id: NonZeroU64::MIN,
                            extend: None,
                        },
                        FeedbackReason {
                            label: "UP 主不感兴趣".into(),
                            kind: FeedbackKind::Dislike,
                            id: second_reason,
                            extend: None,
                        },
                    ],
                }),
                aid: Some(aid),
            },
        );

        for width in [800u16, 390] {
            let (_dir, mut ui) = open_watch_later(false, width)?;
            assert!(ui.screen().id("id:card-more-0").is_err());
            ui.long_press("id:video-card-0")?;
            ui.wait_for("text:不感兴趣")?;
            ui.press("text:不感兴趣")?;
            ui.wait_for("text:选择不感兴趣的原因")?;
            ui.wait_for("text:UP 主不感兴趣")?;
            ui.back()?;
            ui.wait_for("text:播放列表")?;
            ui.back()?;
            ui.wait_for_gone("id:card-actions", std::time::Duration::from_secs(2))?;

            assert!(ui.screen().id("id:card-more-1").is_err());
            ui.long_press("id:video-card-1")?;
            ui.wait_for("text:不感兴趣")?;
            ui.press("text:不感兴趣")?;
            ui.wait_for("id:feed-dismissed-1")?;
            assert!(ui.shows("已减少类似推荐 ·"));
            assert!(ui.shows("撤销"));
            assert!(ui.screen().id("id:video-card-1").is_err());

            ui.press("id:feed-undo-1")?;
            ui.wait_for("id:video-card-1")?;
            assert!(ui.screen().id("id:feed-dismissed-1").is_err());

            ui.send_host_event("giligili.testWatchLaterRoute", json!(true))?;
            assert!(ui.screen().id("id:card-more-0").is_err());
            ui.long_press("id:video-card-0")?;
            ui.wait_for("text:移出稍后再看")?;
            assert!(!ui.shows("不感兴趣"));
        }

        let (_dir, mut tv_ui) = open_watch_later(true, 1280)?;
        tv_ui.long_press("id:video-card-0")?;
        tv_ui.wait_for("text:播放列表")?;
        assert!(!tv_ui.shows("不感兴趣"));
        Ok(())
    }
}
