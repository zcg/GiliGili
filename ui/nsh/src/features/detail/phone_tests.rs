use std::{
    num::{NonZeroU32, NonZeroU64},
    rc::Rc,
    sync::Arc,
    time::Duration,
};

use app_core::{
    Collection, Episode, VideoDetail, VideoPart,
    links::{Bvid, VideoId, VideoLink},
    video::{Note, NotePage, VideoStats},
};
use mobile_client::{
    catalog::{Detail, engagement::Status},
    overlay::Comment,
};
use nsh_core::{Command, platform::Os, prelude::*};
use nsh_engine::EngineConfig;
use nsh_testing::{Headless, windowed_root};
use serde_json::json;
use ui_model::notes::Page;

use super::*;

fn sample_upload(with_owner: bool) -> Arc<Detail> {
    let bvid = match Bvid::parse("BV1et411b73Z") {
        Some(v) => v,
        None => unreachable!(),
    };
    let video = VideoDetail {
        bvid,
        aid: NonZeroU64::new(1001),
        title: "测试投稿视频标题".into(),
        owner: if with_owner {
            "测试UP主".into()
        } else {
            String::new()
        },
        owner_id: with_owner.then_some(NonZeroU64::MIN),
        owner_avatar: None,
        published_at: None,
        stats: Some(VideoStats {
            views: Some(25_000),
            danmaku: Some(120),
            likes: Some(320),
            replies: Some(45),
            coins: Some(18),
            favorites: Some(64),
            shares: Some(9),
        }),
        staff: vec![],
        warning: None,
        description: "视频简介".into(),
        cover: None,
        collection: None,
        interactive: false,
        redirected_episode: None,
        parts: vec![VideoPart {
            number: NonZeroU32::MIN,
            cid: NonZeroU64::new(7001).unwrap_or(NonZeroU64::MIN),
            title: "第一话".into(),
            duration: Some(Duration::from_secs(300)),
        }],
        playback: Ok(()),
    };
    Arc::new(Detail::upload_fixture(video))
}

fn render_fixture(shell: Shell, with_owner: bool) -> View {
    let nav = Navigation::new();
    let detail = sample_upload(with_owner);
    nav.start(Target::Online(detail.requested.clone()));
    let grid_link: GridLink = stored(Rc::new(|_, _| {}));
    let d = Details::new(
        shell,
        detail,
        nav,
        grid_link,
        None,
        None,
        LaunchMode::Fresh {
            start_audio: false,
            follow: None,
            watch_later: false,
        },
    );
    if let Some(panel) = d.workspace.actions() {
        panel.set_guest_for_test();
    }
    on_host_event("test.status", move |val| {
        let Some(panel) = d.workspace.actions() else {
            return;
        };
        match val.as_str() {
            Some("guest") => panel.set_guest_for_test(),
            Some("ready_undisliked") => panel.set_ready_for_test(Status {
                actor: NonZeroU64::MIN,
                liked: false,
                disliked: false,
                coins: 0,
                favorited: false,
            }),
            Some("ready_disliked") => panel.set_ready_for_test(Status {
                actor: NonZeroU64::MIN,
                liked: false,
                disliked: true,
                coins: 0,
                favorited: false,
            }),
            _ => {}
        }
    });
    on_host_event("test.danmaku", move |val| match val.as_str() {
        Some("loading") => d.player.set_danmaku_loading_for_test(),
        Some("unavailable") => d.player.set_danmaku_unavailable_for_test(),
        Some("disabled") => d.player.set_danmaku_enabled_for_test(false),
        Some("enabled") => d.player.set_danmaku_enabled_for_test(true),
        Some("empty") => {
            d.player.set_danmaku_enabled_for_test(true);
            d.player.set_danmaku_rows_for_test(Arc::from([]));
        }
        Some("populated") => {
            d.player.set_danmaku_enabled_for_test(true);
            d.player.set_danmaku_rows_for_test(Arc::from([
                Comment::fixture(
                    NonZeroU64::new(11).unwrap_or(NonZeroU64::MIN),
                    12_500,
                    "前方高能",
                ),
                Comment::fixture(
                    NonZeroU64::new(22).unwrap_or(NonZeroU64::MIN),
                    45_000,
                    "精彩片段",
                ),
            ]));
        }
        _ => {}
    });
    on_host_event("test.notes", move |val| {
        let Some(panel) = d.workspace.notes() else {
            return;
        };
        let p1 = NonZeroU32::MIN;
        let p2 = NonZeroU32::new(2).unwrap_or(NonZeroU32::MIN);
        match val.as_str() {
            Some("failed1") => {
                panel.set_page_for_test(None);
                panel.set_failed_for_test(p1, "网络超时");
            }
            Some("empty") => {
                panel.set_page_for_test(Some(Arc::new(Page::new(
                    p1,
                    NotePage {
                        notes: vec![],
                        has_more: false,
                    },
                ))));
            }
            Some("page1") => {
                panel.set_page_for_test(Some(Arc::new(Page::new(
                    p1,
                    NotePage {
                        notes: vec![Note {
                            id: NonZeroU64::new(501).unwrap_or(NonZeroU64::MIN),
                            author: "笔记作者".into(),
                            summary: "第一页公开笔记摘要".into(),
                            published_at: "今天".into(),
                        }],
                        has_more: true,
                    },
                ))));
            }
            Some("turn_failed") => {
                panel.set_failed_for_test(p2, "服务繁忙");
            }
            Some("page2") => {
                panel.set_page_for_test(Some(Arc::new(Page::new(
                    p2,
                    NotePage {
                        notes: vec![Note {
                            id: NonZeroU64::new(502).unwrap_or(NonZeroU64::MIN),
                            author: "笔记作者二".into(),
                            summary: "第二页公开笔记摘要".into(),
                            published_at: "昨天".into(),
                        }],
                        has_more: false,
                    },
                ))));
            }
            Some("roundtrip_bookmark") => {
                let saved = panel.save();
                panel.set_page_for_test(None);
                panel.restore(saved);
            }
            Some("cancel_check") if !panel.is_loading_for_test() => {
                d.player.message("notes-idle");
            }
            _ => {}
        }
    });
    on_host_event("test.danmaku_liked", move |val| {
        let Some(panel) = d.workspace.actions() else {
            return;
        };
        let cid = NonZeroU64::new(7001).unwrap_or(NonZeroU64::MIN);
        let id = NonZeroU64::new(11).unwrap_or(NonZeroU64::MIN);
        match val.as_str() {
            Some("like_0") => panel.set_danmaku_liked_for_test(cid, id, true),
            Some("unlike_0") => panel.set_danmaku_liked_for_test(cid, id, false),
            _ => {}
        }
    });
    on_host_event("test.full", move |val| {
        if let Some(full) = val.as_bool() {
            d.player.set_full(full);
        }
    });
    d.render()
}

#[component]
fn PhoneWithOwner() -> impl IntoElement {
    crate::with_shell(|shell| render_fixture(shell, true))
}

#[component]
fn PhoneMissingOwner() -> impl IntoElement {
    crate::with_shell(|shell| render_fixture(shell, false))
}

fn start_fixture<F: Component + 'static>(
    width: f32,
    height: f32,
    smallest_width_dp: u16,
) -> Result<(tempfile::TempDir, Headless), String>
where
    F::Props: Default,
{
    let private = tempfile::tempdir().map_err(|e| e.to_string())?;
    let dir = private.path();
    let root = windowed_root::<F>().capabilities_json(
        r#"{"clipboard":true,"host":["giligili.environment","giligili.getEnvironment","giligili.key","giligili.keyUp","giligili.shortcut","giligili.codecs","giligili.fullscreen","giligili.rotate","giligili.canRotate","giligili.secure","test.status","test.danmaku","test.danmaku_liked","test.notes","test.full"]}"#,
    );
    let mut cfg = EngineConfig::new(root);
    cfg.environment.os = Os::Android;
    cfg.environment.clipboard_write_result = true;
    cfg.viewport = Size {
        width: px(width),
        height: px(height),
    };
    cfg.support_dir = Some(dir.join("runtime"));
    cfg.data_dir = Some(dir.join("state"));
    cfg.host
        .send(
            "giligili.environment",
            json!({
                "tv": false,
                "smallest_width_dp": smallest_width_dp,
                "can_rotate": false,
                "online_audio": true,
                "offline": true,
                "pip": false,
                "secure_storage": true,
                "clipboard": true,
                "files": crate::fixture_storage().join("files"),
                "cache": crate::fixture_storage().join("cache")
            }),
        )
        .map_err(|e| e.to_string())?;
    cfg.host
        .handle("giligili.codecs", |call| call.resolve(json!(["video/avc"])));
    cfg.host
        .handle("giligili.fullscreen", |call| call.resolve(Value::Null));
    cfg.host
        .handle("giligili.rotate", |call| call.resolve(json!(false)));
    cfg.host
        .handle("giligili.secure", |call| call.resolve(json!(true)));
    let mut ui = Headless::start(cfg).map_err(|e| e.to_string())?;
    ui.first_render()?;
    Ok((private, ui))
}

fn send_key(ui: &mut Headless, name: &str) -> Result<(), String> {
    if name == "back" {
        return ui.back().map_err(|e| e.to_string());
    }
    ui.send_host_event("giligili.key", json!(name))
        .map_err(|e| e.to_string())
}

#[test]
fn phone_missing_owner_fallback_and_dislike_report_menu() -> Result<(), String> {
    let (_dir, mut ui) = start_fixture::<PhoneMissingOwner>(390., 844., 390)?;
    ui.wait_for("id:detail-more")?;
    ui.send_host_event("test.status", json!("guest"))?;
    assert!(ui.screen().id("id:detail-creator").is_err());
    assert!(ui.screen().matches("id:detail-duration >> text:05:00")?);
    assert!(ui.screen().matches("id:detail-like >> text:320")?);
    assert!(ui.screen().matches("id:detail-coin >> text:18")?);
    assert!(ui.screen().matches("id:detail-favorite >> text:64")?);

    let title = ui
        .screen()
        .layout("id:detail-description")?
        .ok_or("missing title")?
        .bounds;
    let more = ui
        .screen()
        .layout("id:detail-more")?
        .ok_or("missing detail-more")?;
    assert!(!more.hidden && !more.clipped);
    assert!(more.bounds.origin.x.0 >= title.origin.x.0 + title.size.width.0 - 1.);
    assert!((more.bounds.origin.y.0 - title.origin.y.0).abs() < 24.);

    for id in [
        "id:detail-like",
        "id:detail-coin",
        "id:detail-favorite",
        "id:download-open",
        "id:detail-share",
    ] {
        let cell = ui.screen().layout(id)?.ok_or(id)?;
        assert!(!cell.hidden && !cell.clipped, "{id}");
    }

    ui.press("id:detail-more")?;
    ui.wait_for("id:detail-actions-menu")?;
    assert!(ui.shows("更多操作"));
    assert!(ui.shows("点踩"));
    assert!(ui.shows("举报视频"));
    assert!(ui.shows("在浏览器打开"));
    assert!(ui.shows("弹幕列表"));
    assert!(ui.shows("查看笔记"));
    assert!(ui.shows("新建/编辑笔记"));

    ui.press("text:点踩")?;
    ui.wait_for("text:需要登录主账号")?;
    assert!(ui.shows("登录主账号"));
    send_key(&mut ui, "back")?;
    ui.wait_for_gone("id:detail-actions-menu", Duration::from_secs(2))?;

    ui.send_host_event("test.status", json!("ready_disliked"))?;
    ui.press("id:detail-more")?;
    ui.wait_for("text:取消点踩")?;

    ui.set_viewport(Size {
        width: px(844.),
        height: px(390.),
    })?;
    let drawer = ui
        .screen()
        .layout("id:detail-actions-menu")?
        .ok_or("menu drawer")?;
    assert!(!drawer.hidden && !drawer.clipped);
    assert!(ui.shows("取消点踩"));

    send_key(&mut ui, "back")?;
    ui.wait_for_gone("id:detail-actions-menu", Duration::from_secs(2))?;

    ui.send_host_event("test.status", json!("guest"))?;
    ui.press("id:detail-more")?;
    ui.wait_for("text:举报视频")?;
    ui.press("text:举报视频")?;
    ui.wait_for_gone("id:detail-actions-menu", Duration::from_secs(2))?;
    assert!(!ui.shows("需要登录主账号"));
    Ok(())
}

#[test]
fn phone_comment_tabs_and_sort_fit_one_row() -> Result<(), String> {
    let (_dir, mut ui) = start_fixture::<PhoneWithOwner>(320., 680., 320)?;
    ui.wait_for("id:detail-tab-1")?;
    assert!(ui.shows("简介") && ui.shows("评论"));
    assert!(ui.screen().id("id:comment-sort-hot").is_err());
    ui.press("id:detail-tab-1")?;
    ui.wait_for("id:comment-sort-hot")?;
    assert!(ui.shows("最热") && ui.shows("最新"));
    let tab = ui.screen().layout("id:detail-tab-1")?.ok_or("tab")?.bounds;
    for id in [
        "id:comment-sort-hot",
        "id:comment-sort-new",
        "id:comment-refresh",
    ] {
        assert_eq!(ui.screen().count(id)?, 1);
        let control = ui.screen().layout(id)?.ok_or(id)?;
        assert!(!control.hidden && !control.clipped);
        assert!(control.bounds.origin.x.0 >= tab.origin.x.0 + tab.size.width.0);
        assert!((control.bounds.origin.y.0 - tab.origin.y.0).abs() <= 4.);
    }
    ui.press("id:detail-tab-0")?;
    ui.wait_for("id:detail-title")?;
    assert!(ui.screen().id("id:comment-sort-hot").is_err());
    Ok(())
}

#[test]
fn phone_danmaku_inline_and_fullscreen_drawer_separation_and_actions() -> Result<(), String> {
    let (_dir, mut ui) = start_fixture::<PhoneWithOwner>(390., 844., 390)?;
    ui.wait_for("id:detail-more")?;

    ui.press("id:player-more")?;
    ui.wait_for("id:player-more-tools")?;
    assert!(ui.screen().id("id:more-danmaku-list").is_err());
    send_key(&mut ui, "back")?;
    ui.wait_for_gone("id:player-more-tools", Duration::from_secs(2))?;

    ui.press("id:detail-more")?;
    ui.wait_for("text:弹幕列表")?;
    assert!(ui.screen().id("id:detail-tab-0").is_ok());
    assert!(ui.screen().id("id:detail-tab-1").is_ok());
    assert!(ui.screen().id("id:phone-detail-subheader").is_err());
    ui.press("text:弹幕列表")?;
    ui.wait_for("id:detail-timeline")?;
    assert!(ui.screen().id("id:player-fullscreen-drawer").is_err());
    assert!(ui.screen().id("id:phone-detail-subheader").is_ok());
    assert!(ui.screen().id("id:detail-tab-0").is_err());
    assert!(ui.screen().id("id:detail-tab-1").is_err());
    let subheader = ui
        .screen()
        .layout("id:phone-detail-subheader")?
        .ok_or("subheader")?;
    assert!(!subheader.hidden && !subheader.clipped);
    assert!((subheader.bounds.size.height.0 - 45.).abs() <= 2.);
    assert!(ui.screen().id("label:返回简介").is_ok());

    ui.send_host_event("test.danmaku", json!("loading"))?;
    ui.wait_for("text:正在加载弹幕…")?;

    ui.send_host_event("test.danmaku", json!("empty"))?;
    ui.wait_for("text:当前时段暂无弹幕")?;

    ui.send_host_event("test.danmaku", json!("disabled"))?;
    ui.wait_for("text:弹幕已关闭")?;

    ui.send_host_event("test.danmaku", json!("unavailable"))?;
    ui.wait_for("text:当前视频暂不支持弹幕")?;

    ui.send_host_event("test.danmaku", json!("populated"))?;
    ui.wait_for("id:danmaku-row-0")?;
    ui.wait_for("id:danmaku-more-0")?;

    ui.clear_commands();
    ui.press("id:danmaku-row-0")?;
    assert!(ui.screen().commands().iter().any(|(_, cmd)| {
        matches!(cmd, Command::Native { name, args } if name.as_ref() == "seek" && args.as_u64() == Some(12_500))
    }));
    assert!(ui.screen().id("id:detail-timeline").is_ok());

    ui.press("id:danmaku-more-0")?;
    ui.wait_for("id:detail-actions-menu")?;
    assert!(ui.shows("弹幕操作"));
    assert!(ui.shows("复制弹幕"));
    assert!(ui.shows("复制时间点链接"));
    assert!(ui.shows("点赞"));
    assert!(!ui.shows("取消点赞"));
    assert!(ui.shows("举报"));
    send_key(&mut ui, "back")?;
    ui.wait_for_gone("id:detail-actions-menu", Duration::from_secs(2))?;

    ui.send_host_event("test.danmaku_liked", json!("like_0"))?;
    ui.press("id:danmaku-more-0")?;
    ui.wait_for("id:detail-actions-menu")?;
    assert!(ui.shows("取消点赞"));
    assert!(!ui.shows("点赞"));
    send_key(&mut ui, "back")?;
    ui.wait_for_gone("id:detail-actions-menu", Duration::from_secs(2))?;

    ui.send_host_event("test.danmaku_liked", json!("unlike_0"))?;
    ui.press("id:danmaku-more-0")?;
    ui.wait_for("id:detail-actions-menu")?;
    assert!(ui.shows("点赞"));
    assert!(!ui.shows("取消点赞"));
    ui.press("text:复制弹幕")?;
    assert_eq!(ui.screen().clipboard(), Some("前方高能"));
    ui.engine().control().dispatch_event(
        nsh_core::ROOT_ID,
        nsh_core::EventKind::ClipboardWrite,
        nsh_core::EventPayload::Map(vec![("written", nsh_core::PayloadValue::Bool(true))]),
    );
    ui.wait_for("text:弹幕已复制")?;

    ui.send_host_event("test.status", json!("guest"))?;
    ui.long_press("id:danmaku-row-1")?;
    ui.wait_for("text:弹幕操作")?;
    ui.press("text:点赞")?;
    ui.wait_for("text:需要登录主账号")?;
    send_key(&mut ui, "back")?;
    ui.wait_for_gone("id:detail-actions-menu", Duration::from_secs(2))?;

    ui.press("id:danmaku-more-0")?;
    ui.wait_for("text:举报")?;
    ui.press("text:举报")?;
    ui.wait_for("text:选择举报原因")?;
    ui.press("text:其他")?;
    ui.wait_for("id:danmaku-reason")?;
    ui.type_text("id:danmaku-reason", "广告内容")?;
    ui.press("label:保存")?;
    ui.wait_for("text:确认举报这条弹幕？")?;
    assert!(ui.shows("提交举报"));
    send_key(&mut ui, "back")?;
    ui.wait_for_gone("id:detail-actions-menu", Duration::from_secs(2))?;
    assert!(ui.screen().id("id:detail-timeline").is_ok());

    ui.set_viewport(Size {
        width: px(844.),
        height: px(390.),
    })?;
    assert!(ui.screen().id("id:detail-timeline").is_ok());
    ui.set_viewport(Size {
        width: px(390.),
        height: px(844.),
    })?;
    assert!(ui.screen().id("id:detail-timeline").is_ok());

    send_key(&mut ui, "back")?;
    ui.wait_for("id:detail-overview-feed")?;

    ui.set_viewport(Size {
        width: px(844.),
        height: px(390.),
    })?;
    ui.send_host_event("test.full", json!(true))?;
    ui.wait_for("id:player-drawer-danmaku")?;
    let chip = ui
        .screen()
        .layout("id:player-drawer-danmaku")?
        .ok_or("danmaku chip")?;
    let bottom = ui
        .screen()
        .layout("id:player-bottom-bar")?
        .ok_or("bottom bar")?;
    assert!(!chip.hidden && !chip.clipped);
    assert!(chip.bounds.origin.y.0 + chip.bounds.size.height.0 <= bottom.bounds.origin.y.0);

    ui.press("id:player-drawer-danmaku")?;
    ui.wait_for("id:player-fullscreen-drawer")?;
    ui.wait_for("id:detail-timeline")?;
    ui.wait_for("id:danmaku-more-0")?;
    ui.press("id:danmaku-more-0")?;
    ui.wait_for("id:detail-actions-menu")?;
    send_key(&mut ui, "back")?;
    ui.wait_for_gone("id:detail-actions-menu", Duration::from_secs(2))?;
    assert!(ui.screen().id("id:player-fullscreen-drawer").is_ok());

    ui.clear_commands();
    ui.press("id:danmaku-row-1")?;
    ui.wait_for_gone("id:player-fullscreen-drawer", Duration::from_secs(2))?;
    assert!(ui.screen().commands().iter().any(|(_, cmd)| {
        matches!(cmd, Command::Native { name, args } if name.as_ref() == "seek" && args.as_u64() == Some(45_000))
    }));

    ui.set_viewport(Size {
        width: px(390.),
        height: px(844.),
    })?;
    assert!(ui.screen().id("id:player-drawer-danmaku").is_err());
    ui.press("id:player-more")?;
    ui.wait_for("id:more-danmaku-list")?;
    ui.press("id:more-danmaku-list")?;
    ui.wait_for("id:player-fullscreen-drawer")?;
    ui.wait_for("id:detail-timeline")?;
    send_key(&mut ui, "back")?;
    ui.wait_for_gone("id:player-fullscreen-drawer", Duration::from_secs(2))?;
    send_key(&mut ui, "back")?;
    ui.wait_for("id:detail-overview-feed")?;
    Ok(())
}

#[test]
fn phone_public_notes_edge_states_pagination_rotation_and_back() -> Result<(), String> {
    let (_dir, mut ui) = start_fixture::<PhoneWithOwner>(390., 844., 390)?;
    ui.wait_for("id:detail-more")?;
    assert!(ui.screen().id("id:video-notes").is_err());

    ui.press("id:detail-more")?;
    ui.wait_for("text:查看笔记")?;
    assert!(ui.shows("新建/编辑笔记"));
    assert!(ui.screen().id("id:detail-tab-0").is_ok());
    ui.press("text:查看笔记")?;
    ui.wait_for("id:video-notes")?;
    ui.wait_for("id:open-note-editor")?;
    let editor_btn = ui
        .screen()
        .layout("id:open-note-editor")?
        .ok_or("open-note-editor")?;
    assert!(!editor_btn.hidden && !editor_btn.clipped);
    assert!(ui.screen().id("id:phone-detail-subheader").is_ok());
    assert!(ui.screen().id("id:detail-tab-0").is_err());
    assert!(ui.screen().id("id:detail-tab-1").is_err());
    assert!(ui.screen().id("label:返回简介").is_ok());

    ui.send_host_event("test.notes", json!("failed1"))?;
    ui.wait_for("text:网络超时")?;
    assert!(ui.shows("重试"));

    ui.send_host_event("test.notes", json!("empty"))?;
    ui.wait_for("text:暂无笔记")?;
    let notes_area = ui
        .screen()
        .layout("id:video-notes")?
        .ok_or("video-notes")?
        .bounds;
    let empty_text = ui
        .screen()
        .layout("text:暂无笔记")?
        .ok_or("empty notes text")?
        .bounds;
    let area_cx = notes_area.origin.x.0 + notes_area.size.width.0 * 0.5;
    let area_cy = notes_area.origin.y.0 + notes_area.size.height.0 * 0.5;
    let text_cx = empty_text.origin.x.0 + empty_text.size.width.0 * 0.5;
    let text_cy = empty_text.origin.y.0 + empty_text.size.height.0 * 0.5;
    assert!((text_cx - area_cx).abs() < 24., "cx={text_cx} vs {area_cx}");
    assert!((text_cy - area_cy).abs() < 48., "cy={text_cy} vs {area_cy}");

    ui.send_host_event("test.notes", json!("page1"))?;
    ui.wait_for("id:notes-list-1")?;
    ui.wait_for("id:video-note-0")?;
    ui.wait_for("id:notes-page-2")?;
    assert!(ui.shows("第一页公开笔记摘要"));
    assert!(ui.shows("下一页"));

    ui.send_host_event("test.notes", json!("turn_failed"))?;
    ui.wait_for("text:翻页失败，可重新选择  ·  服务繁忙")?;
    assert!(ui.screen().id("id:video-note-0").is_ok());

    ui.send_host_event("test.notes", json!("page2"))?;
    ui.wait_for("id:notes-list-2")?;
    ui.wait_for("id:notes-page-1")?;
    assert!(ui.shows("第二页公开笔记摘要"));
    assert!(ui.shows("上一页"));

    ui.set_viewport(Size {
        width: px(844.),
        height: px(390.),
    })?;
    assert!(ui.screen().id("id:notes-list-2").is_ok());
    ui.set_viewport(Size {
        width: px(390.),
        height: px(844.),
    })?;
    assert!(ui.screen().id("id:notes-list-2").is_ok());

    ui.send_host_event("test.notes", json!("roundtrip_bookmark"))?;
    ui.wait_for("id:notes-list-2")?;
    assert!(ui.shows("第二页公开笔记摘要"));

    ui.press("label:返回简介")?;
    ui.wait_for("id:detail-overview-feed")?;
    assert!(ui.screen().id("id:phone-detail-subheader").is_err());
    assert!(ui.screen().id("id:detail-tab-0").is_ok());
    assert!(ui.screen().id("id:detail-tab-1").is_ok());
    ui.send_host_event("test.notes", json!("cancel_check"))?;
    ui.wait_for("text:notes-idle")?;

    ui.press("id:detail-more")?;
    ui.press("text:查看笔记")?;
    ui.wait_for("id:notes-list-2")?;
    send_key(&mut ui, "back")?;
    ui.wait_for("id:detail-overview-feed")?;
    Ok(())
}

#[test]
fn phone_fullscreen_centered_danmaku_input_pill_responsive_fallback() -> Result<(), String> {
    let (_dir, mut ui) = start_fixture::<PhoneWithOwner>(844., 390., 390)?;
    ui.wait_for("id:detail-more")?;
    ui.send_host_event("test.danmaku", json!("enabled"))?;
    ui.send_host_event("test.full", json!(true))?;
    ui.wait_for("id:player-danmaku-pill")?;

    let pill = ui
        .screen()
        .layout("id:player-danmaku-pill")?
        .ok_or("danmaku pill")?;
    let toggle = ui
        .screen()
        .layout("id:player-danmaku")?
        .ok_or("danmaku toggle")?;
    let settings = ui
        .screen()
        .layout("id:player-danmaku-settings")?
        .ok_or("danmaku settings")?;
    let compose = ui
        .screen()
        .layout("id:player-compose")?
        .ok_or("danmaku compose")?;
    let play = ui
        .screen()
        .layout("id:player-play")
        .or_else(|_| ui.screen().layout("id:player-pause"))?
        .ok_or("play toggle")?;
    let tracks = ui
        .screen()
        .layout("id:player-tracks")?
        .ok_or("tracks chip")?;
    assert!(!pill.hidden && !pill.clipped);
    assert!(!settings.hidden && !settings.clipped);
    assert!((pill.bounds.size.height.0 - 32.).abs() <= 1.5);
    let pill_style = ui
        .screen()
        .view_style("id:player-danmaku-pill")?
        .ok_or("danmaku pill style")?;
    assert_eq!(pill_style.corner_radii, [px(crate::tokens::radius::SM); 4]);
    assert!(pill_style.border_widths.iter().all(|w| w.0 > 0.));
    assert!(pill.bounds.size.width.0 >= 120. && pill.bounds.size.width.0 <= 301.);
    assert!(toggle.bounds.origin.x.0 >= pill.bounds.origin.x.0 - 1.);
    assert!(
        settings.bounds.origin.x.0 >= toggle.bounds.origin.x.0 + toggle.bounds.size.width.0 - 1.
    );
    assert!(
        compose.bounds.origin.x.0 >= settings.bounds.origin.x.0 + settings.bounds.size.width.0 - 1.
    );
    assert!(
        compose.bounds.origin.x.0 + compose.bounds.size.width.0
            <= pill.bounds.origin.x.0 + pill.bounds.size.width.0 + 1.
    );
    assert!(pill.bounds.origin.x.0 > play.bounds.origin.x.0 + play.bounds.size.width.0);
    assert!(pill.bounds.origin.x.0 + pill.bounds.size.width.0 <= tracks.bounds.origin.x.0 + 1.);
    assert!(ui.shows("输入弹幕…"));
    assert!(
        !ui.screen()
            .accessibility_state("id:player-danmaku-settings")?
            .selected
    );

    for id in [
        "id:player-tracks",
        "id:player-rate",
        "id:player-captions",
        "id:player-more",
        "id:player-collapse",
    ] {
        let cell = ui.screen().layout(id)?.ok_or(id)?;
        assert!(!cell.hidden && !cell.clipped, "{id}");
    }

    let before = ui
        .screen()
        .accessibility_state("id:player-danmaku")?
        .checked;
    ui.press("id:player-danmaku")?;
    assert_ne!(
        ui.screen()
            .accessibility_state("id:player-danmaku")?
            .checked,
        before
    );
    ui.press("id:player-danmaku")?;
    assert_eq!(
        ui.screen()
            .accessibility_state("id:player-danmaku")?
            .checked,
        before
    );

    ui.press("id:player-danmaku-settings")?;
    ui.wait_for("id:player-options")?;
    assert!(ui.shows("不透明度"));
    assert!(ui.shows("显示区域"));
    assert!(
        ui.screen()
            .accessibility_state("id:player-danmaku-settings")?
            .selected
    );
    send_key(&mut ui, "back")?;
    ui.wait_for_gone("id:player-options", Duration::from_secs(2))?;
    assert!(
        !ui.screen()
            .accessibility_state("id:player-danmaku-settings")?
            .selected
    );

    ui.press("id:player-compose")?;
    ui.wait_for("id:danmaku-input")?;
    send_key(&mut ui, "back")?;
    ui.wait_for_gone("id:danmaku-input", Duration::from_secs(2))?;

    ui.set_viewport(Size {
        width: px(560.),
        height: px(390.),
    })?;
    ui.wait_for("id:player-danmaku-pill")?;
    let narrow_pill = ui
        .screen()
        .layout("id:player-danmaku-pill")?
        .ok_or("narrow pill")?;
    let narrow_settings = ui
        .screen()
        .layout("id:player-danmaku-settings")?
        .ok_or("narrow danmaku settings")?;
    assert!(!narrow_pill.hidden && !narrow_pill.clipped);
    assert!(!narrow_settings.hidden && !narrow_settings.clipped);
    assert!(narrow_pill.bounds.size.width.0 >= 120.);
    for id in [
        "id:player-tracks",
        "id:player-rate",
        "id:player-captions",
        "id:player-more",
        "id:player-collapse",
    ] {
        let cell = ui.screen().layout(id)?.ok_or(id)?;
        assert!(!cell.hidden && !cell.clipped, "560dp {id}");
    }

    ui.set_viewport(Size {
        width: px(520.),
        height: px(390.),
    })?;
    assert!(ui.screen().id("id:player-danmaku-pill").is_err());
    assert!(ui.screen().id("id:player-danmaku-settings").is_err());
    let fallback_toggle = ui
        .screen()
        .layout("id:player-danmaku")?
        .ok_or("fallback toggle")?;
    let fallback_compose = ui
        .screen()
        .layout("id:player-compose")?
        .ok_or("fallback compose")?;
    assert!(!fallback_toggle.hidden && !fallback_toggle.clipped);
    assert!(!fallback_compose.hidden && !fallback_compose.clipped);
    assert!(!ui.shows("输入弹幕…"));
    ui.press("id:player-compose")?;
    ui.wait_for("id:danmaku-input")?;
    send_key(&mut ui, "back")?;
    ui.wait_for_gone("id:danmaku-input", Duration::from_secs(2))?;

    ui.set_viewport(Size {
        width: px(390.),
        height: px(844.),
    })?;
    assert!(ui.screen().id("id:player-danmaku-pill").is_err());
    assert!(ui.screen().id("id:player-compose").is_ok());
    Ok(())
}

#[test]
fn tablet_upload_non_regression_menus_and_action_bar() -> Result<(), String> {
    let (_dir, mut ui) = start_fixture::<PhoneWithOwner>(1280., 800., 800)?;
    ui.wait_for("id:detail-more")?;
    for id in [
        "id:detail-like",
        "id:detail-coin",
        "id:detail-favorite",
        "id:download-open",
        "id:detail-share",
    ] {
        let cell = ui.screen().layout(id)?.ok_or(id)?;
        assert!(!cell.hidden && !cell.clipped, "{id}");
    }

    ui.press("id:detail-more")?;
    ui.wait_for("id:detail-actions-menu")?;
    assert!(ui.shows("查看笔记"));
    assert!(ui.shows("新建/编辑笔记"));
    assert!(ui.shows("点踩"));
    assert!(ui.shows("举报视频"));
    assert!(!ui.shows("弹幕列表"));
    send_key(&mut ui, "back")?;
    ui.wait_for_gone("id:detail-actions-menu", Duration::from_secs(2))?;

    ui.send_host_event("test.full", json!(true))?;
    ui.wait_for("id:player-drawer-danmaku")?;
    ui.press("id:player-more")?;
    ui.wait_for("id:player-more-tools")?;
    assert!(ui.screen().id("id:more-danmaku-list").is_err());
    assert!(ui.screen().id("id:more-decode").is_ok());
    assert!(ui.screen().id("id:more-super-resolution").is_ok());
    send_key(&mut ui, "back")?;
    ui.wait_for_gone("id:player-more-tools", Duration::from_secs(2))?;
    Ok(())
}

#[test]
fn phone_player_more_exposes_manual_decode_and_super_resolution() -> Result<(), String> {
    let (_dir, mut ui) = start_fixture::<PhoneWithOwner>(390., 844., 390)?;
    ui.wait_for("id:player-more")?;
    ui.press("id:player-more")?;
    ui.wait_for("id:player-more-tools")?;
    ui.wait_for("id:more-decode")?;
    ui.press("id:more-decode")?;
    ui.wait_for("id:player-options")?;
    assert!(ui.shows("自动硬解"));
    assert!(ui.shows("兼容硬解"));
    assert!(ui.shows("软件解码"));
    send_key(&mut ui, "back")?;
    ui.wait_for("id:more-super-resolution")?;
    ui.press("id:more-super-resolution")?;
    ui.wait_for("id:player-options")?;
    assert!(ui.shows("关闭（原画）"));
    assert!(ui.shows("性能 · 通用增强"));
    assert!(ui.shows("质量 · 通用增强"));
    Ok(())
}

#[test]
fn phone_player_inline_danmaku_exposes_advanced_toggle() -> Result<(), String> {
    let (_dir, mut ui) = start_fixture::<PhoneWithOwner>(390., 844., 390)?;
    ui.wait_for("id:player-more")?;
    ui.press("id:player-more")?;
    ui.wait_for("id:player-more-tools")?;
    ui.press("id:more-danmaku")?;
    ui.wait_for("id:player-options")?;
    let advanced = ui.screen().layout("label:高级")?.ok_or("label:高级")?;
    assert!(!advanced.hidden && !advanced.clipped);
    Ok(())
}

#[test]
fn phone_short_wide_player_surface_bleeds_across_left_safe_area_keeping_hud_inset()
-> Result<(), String> {
    let (_dir, mut ui) = start_fixture::<PhoneWithOwner>(915., 412., 412)?;
    ui.set_environment("landscape cutout", |env| {
        env.safe_area = Edges {
            top: px(24.),
            right: px(48.),
            bottom: px(0.),
            left: px(48.),
        };
    })?;
    ui.wait_for("id:detail-player-surface")?;
    ui.wait_for("id:player")?;
    ui.wait_for("id:phone-detail")?;

    let surface = ui
        .screen()
        .layout("id:detail-player-surface")?
        .ok_or("detail-player-surface")?
        .bounds;
    let stage = ui.screen().layout("id:player")?.ok_or("player")?.bounds;
    let inspector = ui
        .screen()
        .layout("id:phone-detail")?
        .ok_or("phone-detail")?
        .bounds;
    let back = ui.screen().layout("label:返回")?.ok_or("back")?.bounds;

    assert!(
        surface.origin.x.0.abs() < 0.5,
        "surface.x={}",
        surface.origin.x.0
    );
    assert!((surface.origin.y.0 - 24.).abs() < 0.5);
    assert!(
        (stage.origin.x.0 - 48.).abs() < 0.5,
        "stage.x={}",
        stage.origin.x.0
    );
    assert!((surface.size.width.0 - (48. + stage.size.width.0)).abs() < 0.5);
    assert!(
        ((surface.origin.x.0 + surface.size.width.0) - inspector.origin.x.0).abs() < 0.5,
        "surface right={} vs inspector left={}",
        surface.origin.x.0 + surface.size.width.0,
        inspector.origin.x.0
    );
    assert!(back.origin.x.0 >= 48., "back.x={}", back.origin.x.0);
    Ok(())
}

#[component]
fn PhoneWithSectionsAndWarning() -> impl IntoElement {
    crate::with_shell(|shell| {
        let nav = Navigation::new();
        let bvid = match Bvid::parse("BV1et411b73Z") {
            Some(v) => v,
            None => unreachable!(),
        };
        let second_bvid = match Bvid::parse("BV1xx411c7mD") {
            Some(v) => v,
            None => unreachable!(),
        };
        let video = VideoDetail {
            bvid: bvid.clone(),
            aid: NonZeroU64::new(1002),
            title: "多分P测试视频".into(),
            owner: "测试UP主".into(),
            owner_id: Some(NonZeroU64::MIN),
            owner_avatar: None,
            published_at: None,
            stats: Some(VideoStats {
                views: Some(12_000),
                danmaku: Some(88),
                likes: Some(100),
                replies: Some(12),
                coins: Some(5),
                favorites: Some(20),
                shares: Some(3),
            }),
            staff: vec![],
            warning: Some("含AI生成内容".into()),
            description: "视频简介".into(),
            cover: None,
            collection: Some(Collection {
                id: NonZeroU64::new(501),
                owner: Some(NonZeroU64::MIN),
                title: "实战合集".into(),
                episodes: vec![
                    Episode {
                        cover: None,
                        link: VideoLink {
                            id: VideoId::Bv(bvid),
                            part: Some(NonZeroU32::MIN),
                            start: None,
                        },
                        cid: NonZeroU64::new(7001),
                        title: "合集第一集".into(),
                        duration: Some(Duration::from_secs(300)),
                    },
                    Episode {
                        cover: None,
                        link: VideoLink {
                            id: VideoId::Bv(second_bvid),
                            part: None,
                            start: None,
                        },
                        cid: NonZeroU64::new(7009),
                        title: "合集第二集".into(),
                        duration: Some(Duration::from_secs(360)),
                    },
                ],
            }),
            interactive: false,
            redirected_episode: None,
            parts: vec![
                VideoPart {
                    number: NonZeroU32::MIN,
                    cid: NonZeroU64::new(7001).unwrap_or(NonZeroU64::MIN),
                    title: "第一话".into(),
                    duration: Some(Duration::from_secs(300)),
                },
                VideoPart {
                    number: NonZeroU32::new(2).unwrap_or(NonZeroU32::MIN),
                    cid: NonZeroU64::new(7002).unwrap_or(NonZeroU64::MIN),
                    title: "第二话".into(),
                    duration: Some(Duration::from_secs(320)),
                },
            ],
            playback: Ok(()),
        };
        let detail = Arc::new(Detail::upload_fixture(video));
        nav.start(Target::Online(detail.requested.clone()));
        let grid_link: GridLink = stored(Rc::new(|_, _| {}));
        Details::new(
            shell,
            detail,
            nav,
            grid_link,
            None,
            None,
            LaunchMode::Fresh {
                start_audio: false,
                follow: None,
                watch_later: false,
            },
        )
        .render()
    })
}

#[test]
fn phone_section_rows_show_full_width_collection_and_parts_info_bars() -> Result<(), String> {
    let (_dir, mut ui) = start_fixture::<PhoneWithSectionsAndWarning>(390., 844., 390)?;
    ui.wait_for("id:detail-sections")?;
    ui.wait_for("id:detail-collection")?;
    ui.wait_for("id:detail-parts")?;
    ui.wait_for("id:detail-warning")?;

    let container = ui
        .screen()
        .layout("id:detail-sections")?
        .ok_or("detail-sections")?;
    let collection = ui
        .screen()
        .layout("id:detail-collection")?
        .ok_or("detail-collection")?;
    let parts = ui
        .screen()
        .layout("id:detail-parts")?
        .ok_or("detail-parts")?;
    let collection_style = ui
        .screen()
        .view_style("id:detail-collection")?
        .ok_or("detail-collection style")?;
    let parts_style = ui
        .screen()
        .view_style("id:detail-parts")?
        .ok_or("detail-parts style")?;

    for (name, row, style) in [
        ("collection", collection, collection_style),
        ("parts", parts, parts_style),
    ] {
        assert!(!row.hidden && !row.clipped, "{name}");
        assert!(
            (row.bounds.size.width.0 - container.bounds.size.width.0).abs() <= 1.,
            "{name} width {} vs container {}",
            row.bounds.size.width.0,
            container.bounds.size.width.0
        );
        assert!(
            (row.bounds.size.height.0 - 38.).abs() <= 0.5,
            "{name} height {}",
            row.bounds.size.height.0
        );
        assert_eq!(style.corner_radii, [px(crate::tokens::radius::SM); 4]);
        assert!(style.border_widths.iter().all(|w| w.0 > 0.));
    }
    assert!(collection.bounds.origin.y.0 > parts.bounds.origin.y.0 + 38.);
    assert!(ui.screen().matches("id:detail-collection >> text:合集 ·")?);
    assert!(
        ui.screen()
            .matches("id:detail-collection >> text:实战合集")?
    );
    assert!(ui.screen().matches("id:detail-collection >> text:1/2")?);
    assert!(ui.screen().matches("id:detail-parts >> text:选集 ·")?);
    assert!(ui.screen().matches("id:detail-parts >> text:第一话")?);
    assert!(ui.screen().matches("id:detail-parts >> text:1/2")?);

    ui.press("id:detail-parts")?;
    ui.wait_for("id:phone-detail-subheader")?;
    assert!(ui.shows("第一话") && ui.shows("第二话"));
    Ok(())
}

#[component]
fn AudioBrowser() -> impl IntoElement {
    crate::with_shell(|shell| {
        let nav = Navigation::new();
        let mut data = sample_upload(false);
        let Some(upload) = Arc::get_mut(&mut data) else {
            unreachable!()
        };
        upload.video.parts.push(VideoPart {
            number: NonZeroU32::new(2).unwrap_or(NonZeroU32::MIN),
            cid: NonZeroU64::new(7002).unwrap_or(NonZeroU64::MIN),
            title: "第二话".into(),
            duration: Some(Duration::from_secs(300)),
        });
        nav.listen(
            Target::Online(data.requested.clone()),
            Some(AudioPreview {
                title: data.video.title.clone(),
                cover: None,
            }),
        );
        view()
            .size_full()
            .child(
                list(100, move |at| {
                    view()
                        .h(px(64.))
                        .bind_test_id(move || format!("browse-row-{}", at.index()))
                        .child(text(move || format!("推荐 {}", at.index())))
                })
                .test_id("browse-rows")
                .estimated_item_size(px(64.))
                .flex_1(),
            )
            .child(nav.audio_strip(shell))
            .child(dynamic(move || {
                if !nav.route.with(DetailRoute::is_open) {
                    return None;
                }
                Some(untracked(|| {
                    let d = Details::new(
                        shell,
                        data.clone(),
                        nav,
                        stored(Rc::new(|_, _| {})),
                        None,
                        None,
                        LaunchMode::Fresh {
                            start_audio: true,
                            follow: None,
                            watch_later: false,
                        },
                    );
                    d.render()
                        .absolute()
                        .inset_0()
                        .style_when(move || !nav.is_open(), |s| s.invisible())
                }))
            }))
            .child(nav.audio_queue(shell))
    })
}

#[test]
fn audio_strip_switches_parts_without_replacing_the_browse_list() -> Result<(), String> {
    let (_dir, mut ui) = start_fixture::<AudioBrowser>(390., 844., 390)?;
    ui.wait_for("id:audio-strip")?;
    assert!(ui.screen().id("id:native-player").is_err());
    ui.scroll("id:browse-rows", px(1500.))?;
    let anchor = "id:browse-row-26";
    ui.wait_for(anchor)?;
    let before = ui.screen().layout(anchor)?.ok_or("browse row")?.bounds;
    ui.press("id:audio-strip-list")?;
    ui.wait_for("id:audio-episode-1")?;
    ui.back()?;
    assert!(ui.screen().id("id:audio-queue").is_err());
    ui.press("id:audio-strip-list")?;
    ui.press("id:audio-episode-1")?;
    ui.wait_for("id:audio-strip-resume")?;
    assert!(
        ui.screen()
            .texts()
            .iter()
            .any(|title| title.contains("P2 · 第二话"))
    );
    assert!(ui.screen().id("id:audio-queue").is_err());
    assert_eq!(
        ui.screen().layout(anchor)?.ok_or("browse row")?.bounds,
        before
    );
    ui.press("id:audio-strip-resume")?;
    assert!(ui.screen().id("id:audio-strip").is_err());
    ui.wait_for("id:native-player")?;
    let player = ui.screen().id("id:native-player")?;
    ui.back()?;
    ui.wait_for("id:audio-strip")?;
    ui.press("id:audio-strip-resume")?;
    assert!(ui.screen().id("id:audio-strip").is_err());
    assert_eq!(ui.screen().id("id:native-player")?, player);
    ui.back()?;
    ui.press("id:audio-strip-close")?;
    assert!(ui.screen().id("id:audio-strip").is_err());
    assert!(ui.screen().id("id:native-player").is_err());
    Ok(())
}

#[component]
fn PendingAudioStrip() -> impl IntoElement {
    crate::with_shell(|shell| {
        let nav = Navigation::new();
        let target = Target::Online(sample_upload(false).requested.clone());
        let first = target.clone();
        let second = target.clone();
        view()
            .size_full()
            .child(
                view()
                    .test_id("start-audio")
                    .role(AccessibilityRole::Button)
                    .on_press(move || {
                        nav.listen(
                            first.clone(),
                            Some(AudioPreview {
                                title: "第一条视频".into(),
                                cover: None,
                            }),
                        );
                    })
                    .child(text("开始听视频")),
            )
            .child(
                view()
                    .test_id("fail-audio")
                    .role(AccessibilityRole::Button)
                    .on_press(move || {
                        if let Some(strip) = nav.audio.get_untracked() {
                            nav.audio.set(Some(strip::Strip::Failed {
                                preview: strip.preview().cloned(),
                            }));
                        }
                    })
                    .child(text("触发失败")),
            )
            .child(
                view()
                    .test_id("replace-audio")
                    .role(AccessibilityRole::Button)
                    .on_press(move || {
                        nav.listen(
                            second.clone(),
                            Some(AudioPreview {
                                title: "第二条视频".into(),
                                cover: None,
                            }),
                        );
                    })
                    .child(text("切另一条")),
            )
            .child(nav.audio_strip(shell))
            .child(dynamic(move || {
                if !nav.is_open() {
                    return None;
                }
                Some(view().test_id("expanded-detail").child(text("详情页")))
            }))
    })
}

#[test]
fn listen_starts_in_audio_strip_with_loading_preview_and_failure_fallback() -> Result<(), String> {
    let (_dir, mut ui) = start_fixture::<PendingAudioStrip>(390., 844., 390)?;
    ui.wait_for("id:start-audio")?;
    assert!(ui.screen().id("id:audio-strip").is_err());
    assert!(ui.screen().id("id:expanded-detail").is_err());
    ui.press("id:start-audio")?;
    ui.wait_for("id:audio-strip")?;
    assert!(ui.screen().id("id:expanded-detail").is_err());
    assert!(ui.shows("第一条视频"));
    assert!(ui.shows("正在加载音频…"));
    ui.press("id:fail-audio")?;
    ui.wait_for("text:加载失败，点此查看")?;
    assert!(ui.shows("第一条视频"));
    assert!(ui.screen().id("id:expanded-detail").is_err());
    ui.press("id:replace-audio")?;
    ui.wait_for("text:第二条视频")?;
    assert!(ui.shows("正在加载音频…"));
    assert!(ui.screen().id("id:expanded-detail").is_err());
    ui.press("id:audio-strip-resume")?;
    ui.wait_for("id:expanded-detail")?;
    assert!(ui.screen().id("id:audio-strip").is_err());
    Ok(())
}

#[test]
fn tablet_sidebar_shows_current_parts_and_expands_the_description() -> Result<(), String> {
    let (_dir, mut ui) = start_fixture::<PhoneWithSectionsAndWarning>(1280., 800., 800)?;
    ui.wait_for("id:detail-action-bar")?;
    assert!(ui.shows("展开"));
    assert!(!ui.shows("视频简介"));
    assert!(ui.shows("含AI生成内容"));
    assert!(
        ui.screen()
            .matches("id:detail-stats-line >> text:1.2万 播放 · 88 弹幕 · 第 1 P")?
    );
    let first = "id:detail-preview-0";
    let second = "id:detail-preview-1";
    assert!(ui.screen().accessibility_state(first)?.selected);
    assert!(!ui.screen().accessibility_state(second)?.selected);
    assert!(ui.screen().matches("id:detail-preview-1 >> text:第二话")?);
    assert!(ui.screen().matches("id:detail-preview-1 >> text:05:20")?);
    ui.press("id:detail-intro-toggle")?;
    ui.wait_for("id:detail-inline-description")?;
    assert!(ui.shows("收起"));
    assert!(ui.shows("视频简介"));
    ui.press("id:detail-intro-toggle")?;
    ui.press(second)?;
    ui.wait_until("selected part", Duration::from_secs(2), |s| {
        s.accessibility_state(second).is_ok_and(|row| row.selected)
    })?;
    assert!(ui.shows("2/2"));
    ui.set_viewport(Size::new(px(740.), px(1060.)))?;
    assert!(ui.screen().id(second).is_err());
    ui.set_viewport(Size::new(px(1060.), px(740.)))?;
    ui.wait_for(second)?;
    assert!(ui.screen().accessibility_state(second)?.selected);
    ui.press("id:detail-overview-parts")?;
    assert!(ui.screen().accessibility_state("id:detail-parts")?.selected);
    Ok(())
}
