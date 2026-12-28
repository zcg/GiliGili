use super::*;
use mobile_client::live::{Browse as LiveSection, LiveArea, LiveSubarea};
use nsh_core::platform::Os;
use nsh_engine::EngineConfig;
use nsh_testing::{Headless, windowed_root};
use serde_json::json;
use std::num::{NonZeroU32, NonZeroU64};

fn live_page(rooms: std::ops::RangeInclusive<u64>, next: Option<u32>) -> catalog::Page {
    let items = rooms
        .map(|id| Card {
            target: Target::Live(NonZeroU64::new(id).unwrap()),
            title: format!("关注直播间 {id}"),
            owner: format!("主播 {id} · 游戏"),
            cover: None,
            views: Some(id * 100),
            duration: None,
            progress: None,
            document: None,
            post: None,
            published: None,
            owner_id: None,
            danmaku: None,
            viewed_at: None,
            history_key: None,
            badge: Some("直播中".into()),
        })
        .collect();
    catalog::Page {
        items,
        next: next.and_then(NonZeroU32::new).map(Cursor::Page),
    }
}

fn live_areas_fixture() -> Vec<LiveArea> {
    vec![
        LiveArea {
            id: NonZeroU32::new(2).unwrap(),
            name: "网游".into(),
            children: vec![
                LiveSubarea {
                    id: NonZeroU32::new(86).unwrap(),
                    name: "英雄联盟".into(),
                },
                LiveSubarea {
                    id: NonZeroU32::new(92).unwrap(),
                    name: "无畏契约".into(),
                },
            ],
        },
        LiveArea {
            id: NonZeroU32::new(3).unwrap(),
            name: "手游".into(),
            children: vec![],
        },
    ]
}

#[component]
fn LiveHarness() -> impl IntoElement {
    crate::with_shell(|shell| {
        let b = browser(shell);
        b.confirm.listen(b);
        b.route
            .set(Browse::Live(LiveSection::Following, "关注".into()));
        b.display(live_page(101..=112, None).into(), Load::Open);
        b.load.set(FeedLoad::Idle);
        on_host_event("giligili.key", move |event| {
            if b.detail.is_open_untracked() || b.sheet.get_untracked().is_some() {
                if event.as_str() == Some("back") && b.detail.is_open_untracked() {
                    b.detail.pop();
                }
                return;
            }
            if let Some(key) = event.as_str() {
                b.key(key);
            }
        });
        on_host_event("test.live", move |event| match event.as_str() {
            Some("append_page_2") => {
                b.display(live_page(113..=118, None).into(), Load::More);
                b.load.set(FeedLoad::Idle);
            }
            Some("empty") => {
                b.reset_grid();
                b.route
                    .set(Browse::Live(LiveSection::Following, "关注".into()));
                b.display(
                    catalog::Page {
                        items: vec![],
                        next: None,
                    }
                    .into(),
                    Load::Open,
                );
                b.load.set(FeedLoad::Idle);
            }
            Some("error_initial") => {
                b.reset_grid();
                b.route
                    .set(Browse::Live(LiveSection::Following, "关注".into()));
                b.load.set(FeedLoad::Failed {
                    mode: Load::Refresh,
                    message: "网络连接失败".into(),
                    needs_sign_in: false,
                });
            }
            Some("error_refresh") => {
                b.route
                    .set(Browse::Live(LiveSection::Following, "关注".into()));
                b.display(live_page(201..=204, None).into(), Load::Open);
                b.load.set(FeedLoad::Failed {
                    mode: Load::Refresh,
                    message: "网络连接失败".into(),
                    needs_sign_in: false,
                });
            }
            Some("error_more") => {
                b.load.set(FeedLoad::Failed {
                    mode: Load::More,
                    message: "加载下一页失败".into(),
                    needs_sign_in: false,
                });
            }
            Some("stale_switch") => {
                b.route
                    .set(Browse::Live(LiveSection::Following, "关注".into()));
                b.request.start(async move {
                    timer(std::time::Duration::from_millis(60)).await;
                    b.display(live_page(901..=903, None).into(), Load::Open);
                });
                b.go(Browse::Live(LiveSection::Hot, "热门".into()));
                b.request.cancel();
                b.display(live_page(301..=302, None).into(), Load::Open);
                b.load.set(FeedLoad::Idle);
            }
            Some("areas") => {
                let areas = live_areas_fixture();
                let first = areas[0].id;
                let name = areas[0].name.clone();
                b.sections.set_test_areas(areas);
                b.route.set(Browse::Live(
                    LiveSection::Area {
                        parent: first,
                        child: None,
                    },
                    name,
                ));
                b.display(live_page(401..=406, None).into(), Load::Open);
                b.load.set(FeedLoad::Idle);
            }
            _ => {}
        });
        view()
            .size_full()
            .bg(tokens::BG)
            .child(match shell.family {
                UiFamily::Phone => b.phone_workspace(),
                UiFamily::LargeScreen => b.large_workspace(),
            })
            .child(dynamic(move || {
                b.sheet.get().map(|sheet| match sheet {
                    Sheet::Section(i) => b.sections.options(b, i).into_element(),
                    Sheet::Areas => areas::page(b).into_element(),
                    _ => view().into_element(),
                })
            }))
            .child(dynamic(move || match b.detail.route.get() {
                detail::DetailRoute::Open {
                    target: Target::Live(room),
                    ..
                } => Some(
                    view()
                        .test_id("mock-live-room")
                        .absolute()
                        .inset_0()
                        .bg(tokens::BG)
                        .child(text(format!("live-room-{room}"))),
                ),
                _ => None,
            }))
    })
}

fn start_harness(
    tv: bool,
    width: f32,
    height: f32,
    sw: u16,
) -> Result<(tempfile::TempDir, Headless), String> {
    let private = tempfile::tempdir().map_err(|e| e.to_string())?;
    let dir = private.path();
    let root = windowed_root::<LiveHarness>()
        .app_id("io.github.giligili.live.test")
        .capabilities_json(
            r#"{"host":["giligili.environment","giligili.getEnvironment","giligili.key","giligili.keyUp","giligili.codecs","test.live"]}"#,
        );
    let mut cfg = EngineConfig::new(root);
    cfg.environment.os = Os::Android;
    cfg.viewport = Size {
        width: px(width),
        height: px(height),
    };
    cfg.support_dir = Some(dir.join("runtime"));
    cfg.data_dir = Some(dir.join("state"));
    let launch = json!({
        "tv": tv,
        "smallest_width_dp": sw,
        "secure_storage": true,
        "files": crate::fixture_storage().join("files"),
        "cache": crate::fixture_storage().join("cache")
    });
    cfg.host
        .send("giligili.environment", launch)
        .map_err(|e| e.to_string())?;
    cfg.host
        .handle("giligili.codecs", |call| call.resolve(json!(["video/avc"])));
    let mut ui = Headless::start(cfg).map_err(|e| e.to_string())?;
    ui.first_render()?;
    Ok((private, ui))
}

#[test]
fn following_live_rows_paginate_deduplicate_and_stop_at_tail() {
    let mut rows = Rows::default();
    rows.append(live_page(101..=109, Some(2)));
    assert_eq!(rows.items.len(), 9);
    assert_eq!(
        rows.tail.cursor(),
        Some(&Cursor::Page(NonZeroU32::new(2).unwrap()))
    );
    rows.append(live_page(108..=114, None));
    assert_eq!(rows.items.len(), 14);
    assert!(!rows.tail.has_more());
    assert_eq!(rows.items[0].target.key(), "live/101");
    assert_eq!(rows.items[13].target.key(), "live/114");
}

#[test]
fn phone_following_live_covers_pagination_rotation_room_return_errors_and_cancellation()
-> Result<(), String> {
    let (_private, mut ui) = start_harness(false, 390., 844., 412)?;
    ui.wait_for("id:live-tab-following")?;
    assert!(
        ui.screen()
            .accessibility_state("id:live-tab-following")?
            .selected
    );
    ui.wait_for("id:video-card-0")?;
    assert!(ui.shows("关注直播间 101") && !ui.shows("直播中"));

    ui.send_host_event("test.live", json!("append_page_2"))?;
    ui.scroll("id:videos", px(1600.))?;
    ui.wait_for("text:关注直播间 118")?;

    ui.scroll("id:videos", px(-1600.))?;
    ui.wait_for("id:video-card-3")?;
    ui.press("id:video-card-3")?;
    ui.wait_for("text:live-room-104")?;
    ui.send_host_event("giligili.key", json!("back"))?;
    assert!(ui.screen().id("id:mock-live-room").is_err());
    ui.wait_for("id:video-card-3")?;

    let portrait_x = ui
        .screen()
        .layout("id:video-card-2")?
        .ok_or("portrait card 2")?
        .bounds
        .origin
        .x
        .0;
    ui.set_viewport(Size {
        width: px(844.),
        height: px(390.),
    })?;
    ui.wait_for("id:side-rail")?;
    assert!(
        ui.screen()
            .accessibility_state("id:live-tab-following")?
            .selected
    );
    assert!(ui.shows("关注直播间 101"));
    let landscape_x = ui
        .screen()
        .layout("id:video-card-2")?
        .ok_or("landscape card 2")?
        .bounds
        .origin
        .x
        .0;
    assert!(landscape_x > portrait_x);

    ui.send_host_event("test.live", json!("empty"))?;
    ui.wait_for("id:grid-empty")?;
    assert!(ui.shows("关注的主播暂未开播") && !ui.shows("重新加载"));

    ui.send_host_event("test.live", json!("error_initial"))?;
    ui.wait_for("id:grid-empty")?;
    assert!(ui.shows("网络连接失败") && ui.shows("重试"));

    ui.send_host_event("test.live", json!("error_refresh"))?;
    ui.wait_for("id:refresh-failed")?;
    assert!(ui.shows("更新失败，已保留原内容"));
    assert!(ui.shows("关注直播间 201"));

    ui.send_host_event("test.live", json!("error_more"))?;
    ui.scroll("id:videos", px(600.))?;
    ui.wait_for("text:加载下一页失败 · 重试")?;

    ui.send_host_event("test.live", json!("stale_switch"))?;
    std::thread::sleep(std::time::Duration::from_millis(90));
    ui.wait_for("text:关注直播间 301")?;
    assert!(!ui.shows("关注直播间 901"));
    assert!(ui.screen().accessibility_state("id:live-tab-hot")?.selected);
    Ok(())
}

#[test]
fn tv_following_live_restores_focus_by_content_and_navigates_areas() -> Result<(), String> {
    let (_private, mut ui) = start_harness(true, 960., 540., 540)?;
    ui.wait_for("id:channel-option-2")?;
    assert!(
        ui.screen()
            .accessibility_state("id:channel-option-2")?
            .selected
    );
    ui.wait_for("id:video-card-0")?;
    ui.send_host_event("giligili.key", json!("right"))?;
    assert!(ui.screen().accessibility_state("id:video-card-1")?.selected);
    ui.send_host_event("giligili.key", json!("ok"))?;
    ui.send_host_event("giligili.keyUp", json!("ok"))?;
    ui.wait_for("text:live-room-102")?;
    ui.send_host_event("giligili.key", json!("back"))?;
    assert!(ui.screen().id("id:mock-live-room").is_err());
    assert!(ui.screen().accessibility_state("id:video-card-1")?.selected);

    ui.send_host_event("test.live", json!("areas"))?;
    ui.wait_for("id:live-area-0")?;
    ui.wait_for("id:live-subarea")?;
    ui.send_host_event("giligili.key", json!("up"))?;
    assert!(ui.screen().accessibility_state("id:live-area-0")?.selected);
    ui.send_host_event("giligili.key", json!("right"))?;
    ui.send_host_event("giligili.key", json!("right"))?;
    assert!(ui.screen().accessibility_state("id:live-subarea")?.selected);
    ui.send_host_event("giligili.key", json!("ok"))?;
    ui.wait_for("id:section-options")?;
    assert!(ui.shows("英雄联盟") && ui.shows("无畏契约"));
    ui.send_host_event("giligili.key", json!("back"))?;
    assert!(ui.screen().id("id:section-options").is_err());
    assert!(ui.screen().accessibility_state("id:live-subarea")?.selected);

    ui.send_host_event("test.live", json!("empty"))?;
    ui.wait_for("id:grid-empty")?;
    assert!(ui.shows("关注的主播暂未开播") && ui.shows("重新加载"));
    Ok(())
}

#[test]
fn phone_live_header_groups_tabs_in_segmented_control_with_bordered_area_button()
-> Result<(), String> {
    let (_private, mut ui) = start_harness(false, 390., 844., 412)?;
    ui.wait_for("id:live-tab-segment")?;
    ui.wait_for("id:live-tab-following")?;
    ui.wait_for("id:live-tab-hot")?;
    ui.wait_for("id:areas-open")?;

    let seg = ui
        .screen()
        .layout("id:live-tab-segment")?
        .ok_or("live-tab-segment")?;
    let following = ui
        .screen()
        .layout("id:live-tab-following")?
        .ok_or("live-tab-following")?;
    let hot = ui
        .screen()
        .layout("id:live-tab-hot")?
        .ok_or("live-tab-hot")?;
    let areas = ui.screen().layout("id:areas-open")?.ok_or("areas-open")?;

    assert!(!seg.hidden && !seg.clipped);
    assert!((seg.bounds.size.height.0 - 32.).abs() <= 0.5);
    assert!(following.bounds.origin.x.0 >= seg.bounds.origin.x.0 - 0.5);
    assert!(
        hot.bounds.origin.x.0 + hot.bounds.size.width.0
            <= seg.bounds.origin.x.0 + seg.bounds.size.width.0 + 0.5
    );
    assert!((areas.bounds.size.height.0 - 32.).abs() <= 0.5);
    assert!(areas.bounds.origin.x.0 >= seg.bounds.origin.x.0 + seg.bounds.size.width.0);

    let area_idle_style = ui
        .screen()
        .view_style("id:areas-open")?
        .ok_or("areas-open style")?;
    assert_eq!(area_idle_style.background_color, None);
    assert_eq!(
        area_idle_style.corner_radii,
        [px(crate::tokens::radius::SM); 4]
    );
    assert!(area_idle_style.border_widths.iter().all(|w| w.0 > 0.));

    ui.send_host_event("test.live", json!("areas"))?;
    ui.wait_for("text:网游")?;
    assert!(
        !ui.screen()
            .accessibility_state("id:live-tab-following")?
            .selected
    );
    assert!(!ui.screen().accessibility_state("id:live-tab-hot")?.selected);
    assert!(ui.screen().accessibility_state("id:areas-open")?.selected);

    let area_active_style = ui
        .screen()
        .view_style("id:areas-open")?
        .ok_or("areas-open active style")?;
    assert!(area_active_style.background_color.is_some());
    assert_eq!(
        area_active_style.corner_radii,
        [px(crate::tokens::radius::SM); 4]
    );
    assert_ne!(
        area_active_style.border_colors[0],
        area_idle_style.border_colors[0]
    );
    Ok(())
}
