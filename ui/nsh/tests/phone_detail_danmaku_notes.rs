use nsh_core::{platform::Os, prelude::*};
use nsh_engine::EngineConfig;
use nsh_testing::{Headless, windowed_root};
use serde_json::json;
use std::time::Duration;
use ui_nsh::{
    kit::{
        player_chrome::{
            QuickActionTile, ToolEntry, hud_chip, more_tools_sheet_with_quick_actions,
        },
        sheet::{SheetConfig, adaptive_sheet, sheet_row},
    },
    policy::{DeviceKind, InputMode, Inset, UiContext, WindowClass, reactive_context},
    tokens,
};

#[component]
fn PhoneDetailSurfaces() -> impl IntoElement {
    let ctx = reactive_context(DeviceKind::Handheld, signal(false), Some(390.));
    let sheet_open = signal(false);
    let more_open = signal(false);
    let fullscreen = signal(false);
    let focus = signal(0usize);
    let quick = signal(vec![
        QuickActionTile::new("more-speed", tokens::icons::SPEED, "倍速").with_value("1×"),
    ]);
    let entries = computed(move || {
        let mut items = vec![ToolEntry::submenu(
            "more-danmaku",
            tokens::icons::CHAT,
            "弹幕设置",
            Some("开启".into()),
        )];
        if fullscreen.get() {
            items.push(ToolEntry::action(
                "more-danmaku-list",
                tokens::icons::LIST,
                "弹幕列表",
            ));
        }
        items
    });
    let entries_sig = signal(vec![]);
    effect(move || entries_sig.set(entries.get()));
    on_host_event("giligili.key", move |e| {
        if e.as_str() == Some("back") {
            if more_open.get_untracked() {
                more_open.set(false);
            } else if sheet_open.get_untracked() {
                sheet_open.set(false);
            }
        }
    });
    on_host_event("test.fullscreen", move |e| {
        if let Some(full) = e.as_bool() {
            fullscreen.set(full);
        }
    });
    view()
        .size_full()
        .child(
            view()
                .flex_row()
                .items_center()
                .gap(px(8.))
                .child(
                    view()
                        .test_id("open-sheet")
                        .size(px(44.))
                        .on_press(move || sheet_open.set(true))
                        .child(text("更多操作")),
                )
                .child(
                    view()
                        .test_id("open-more")
                        .size(px(44.))
                        .on_press(move || more_open.set(true))
                        .child(text("更多工具")),
                )
                .child(when(
                    move || fullscreen.get() && ctx.get().window == WindowClass::ShortWide,
                    move || {
                        hud_chip(
                            ctx,
                            "弹幕列表",
                            || false,
                            move || sheet_open.get(),
                            move || sheet_open.set(true),
                        )
                        .test_id("player-drawer-danmaku")
                    },
                )),
        )
        .child(when(sheet_open, move || {
            adaptive_sheet(
                ctx,
                SheetConfig::new("detail-actions-menu", "更多操作"),
                move || sheet_open.set(false),
                view()
                    .flex_col()
                    .child(sheet_row(
                        ctx,
                        None,
                        "点踩",
                        None,
                        || false,
                        || false,
                        false,
                        true,
                        move || sheet_open.set(false),
                    ))
                    .child(sheet_row(
                        ctx,
                        None,
                        "举报视频",
                        Some("在浏览器打开".into()),
                        || false,
                        || false,
                        false,
                        true,
                        move || sheet_open.set(false),
                    )),
            )
        }))
        .child(when(more_open, move || {
            more_tools_sheet_with_quick_actions(
                ctx,
                "更多播放工具",
                quick,
                entries_sig,
                focus,
                move || more_open.set(false),
                |_| {},
                move |idx| {
                    if idx == 1 {
                        more_open.set(false);
                        sheet_open.set(true);
                    }
                },
            )
        }))
}

#[test]
fn phone_portrait_and_shortwide_detail_sheets_and_danmaku_entries_adapt_cleanly()
-> Result<(), String> {
    let portrait = UiContext::from_metrics(
        DeviceKind::Handheld,
        InputMode::Touch,
        Size {
            width: px(390.),
            height: px(844.),
        },
        Inset::ZERO,
        Some(390.),
    );
    assert!(portrait.is_phone());
    assert_eq!(portrait.window, WindowClass::Compact);
    assert!(portrait.prefers_bottom_sheet());

    let short_wide = UiContext::from_metrics(
        DeviceKind::Handheld,
        InputMode::Touch,
        Size {
            width: px(844.),
            height: px(390.),
        },
        Inset::ZERO,
        Some(390.),
    );
    assert!(short_wide.is_phone());
    assert_eq!(short_wide.window, WindowClass::ShortWide);
    assert!(!short_wide.prefers_bottom_sheet());
    assert_eq!(short_wide.sheet_drawer_width(), 320.);

    let tablet = UiContext::from_metrics(
        DeviceKind::Handheld,
        InputMode::Touch,
        Size {
            width: px(1280.),
            height: px(800.),
        },
        Inset::ZERO,
        Some(800.),
    );
    assert!(tablet.is_tablet());
    assert!(!tablet.is_phone());

    let mut cfg = EngineConfig::new(windowed_root::<PhoneDetailSurfaces>());
    cfg.environment.os = Os::Android;
    cfg.viewport = Size {
        width: px(390.),
        height: px(844.),
    };
    let mut ui = Headless::start(cfg).map_err(|e| e.to_string())?;
    ui.first_render()?;

    ui.press("id:open-sheet")?;
    ui.wait_for("id:detail-actions-menu")?;
    let portrait_row = ui
        .screen()
        .layout("text:点踩")?
        .ok_or("portrait row")?
        .bounds;
    assert!(portrait_row.origin.x.0 < 100.);

    ui.set_viewport(Size {
        width: px(844.),
        height: px(390.),
    })?;
    let drawer_row = ui.screen().layout("text:点踩")?.ok_or("drawer row")?.bounds;
    assert!(drawer_row.origin.x.0 >= 450.);
    ui.send_host_event("giligili.key", json!("back"))?;
    ui.wait_for_gone("id:detail-actions-menu", Duration::from_secs(2))?;

    ui.set_viewport(Size {
        width: px(390.),
        height: px(844.),
    })?;
    ui.press("id:open-more")?;
    ui.wait_for("id:player-more-tools")?;
    assert!(ui.screen().id("id:more-danmaku-list").is_err());
    ui.send_host_event("giligili.key", json!("back"))?;
    ui.wait_for_gone("id:player-more-tools", Duration::from_secs(2))?;

    ui.send_host_event("test.fullscreen", json!(true))?;
    assert!(ui.screen().id("id:player-drawer-danmaku").is_err());
    ui.press("id:open-more")?;
    ui.wait_for("id:more-danmaku-list")?;
    ui.press("id:more-danmaku-list")?;
    ui.wait_for("id:detail-actions-menu")?;
    ui.send_host_event("giligili.key", json!("back"))?;
    ui.wait_for_gone("id:detail-actions-menu", Duration::from_secs(2))?;

    ui.set_viewport(Size {
        width: px(844.),
        height: px(390.),
    })?;
    ui.wait_for("id:player-drawer-danmaku")?;
    let chip = ui
        .screen()
        .layout("id:player-drawer-danmaku")?
        .ok_or("danmaku chip")?;
    assert!(!chip.hidden && !chip.clipped);
    assert!(chip.bounds.size.height.0 >= 32.);
    Ok(())
}
