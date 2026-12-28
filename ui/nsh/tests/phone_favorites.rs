mod common;
use common::*;
use nsh_core::platform::Os;
use nsh_core::prelude::*;
use nsh_engine::EngineConfig;
use nsh_testing::{Headless, windowed_root};
use ui_nsh::kit::sheet::{SheetConfig, adaptive_sheet};
use ui_nsh::policy::{DeviceKind, InputMode, Inset, UiContext, WindowClass, reactive_context};

#[test]
fn phone_guest_separates_history_and_favorites_from_watch_later() -> Result<(), String> {
    let (_root, mut ui) = guest_with_device(false, false, true, true, Some(412))?;
    ui.set_viewport(Size {
        width: px(390.),
        height: px(780.),
    })?;

    expect(&mut ui, "id:nav-mine")?;
    ui.press("id:nav-mine")?;
    expect(&mut ui, "id:mine-history")?;

    ui.press("id:mine-history")?;
    assert!(ui.screen().id("id:library-sections").is_err());
    expect(&mut ui, "id:history-heading")?;
    expect(&mut ui, "id:history-find")?;
    expect(&mut ui, "id:grid-empty")?;
    assert!(ui.screen().id("id:history-source").is_err());
    assert!(ui.shows("观看记录"));
    assert!(!ui.shows("本机历史"));
    assert!(ui.screen().id("id:history-edit").is_err());
    assert!(ui.screen().id("id:favorites-toggle").is_err());

    let empty_cta = ui
        .screen()
        .view_style("label:回到首页")?
        .ok_or("missing empty CTA style")?;
    assert_eq!(
        empty_cta.background_color.map(|c| c >> 8),
        Some(ui_model::design::SURFACE)
    );
    assert!(empty_cta.border_widths[0].0 >= 1.);
    assert_eq!(empty_cta.border_colors[0] >> 8, ui_model::design::BORDER);
    assert!((empty_cta.border_colors[0] & 0xff) > 0);

    ui.back()?;
    ui.wait_for("id:mine-later")?;
    ui.press("id:mine-later")?;
    expect(&mut ui, "id:library-filters")?;
    assert!(ui.shows("媒体库"));
    assert!(
        ui.screen()
            .accessibility_state("id:library-section-1")?
            .selected
    );

    assert!(ui.screen().id("id:library-section-3").is_err());
    assert_eq!(
        ui.screen().id("label:观看记录")?,
        ui.screen().id("id:library-section-0")?
    );

    ui.press("id:library-section-2")?;
    expect(&mut ui, "id:favorites-heading")?;
    expect(&mut ui, "id:library-sign-in")?;
    assert!(ui.screen().id("id:library-sections").is_err());
    assert!(ui.screen().id("id:favorites-search").is_err());
    assert!(ui.screen().id("id:new-folder").is_err());
    assert!(ui.shows("收藏与订阅"));
    assert!(ui.shows("请登录并选择主账号"));
    assert!(ui.shows("登录主账号"));

    let sign_in_cta = ui
        .screen()
        .view_style("label:登录主账号")?
        .ok_or("missing sign-in CTA style")?;
    assert_eq!(
        sign_in_cta.background_color.map(|c| c >> 8),
        Some(ui_model::design::ACCENT)
    );

    ui.set_viewport(Size {
        width: px(820.),
        height: px(390.),
    })?;
    expect(&mut ui, "id:favorites-heading")?;
    expect(&mut ui, "id:library-sign-in")?;
    assert!(ui.screen().id("id:library-sections").is_err());

    ui.back()?;
    expect(&mut ui, "id:mine-favorites")?;
    Ok(())
}

#[component]
fn AdaptiveSheetFixture() -> impl IntoElement {
    let keys = signal(false);
    let ctx = reactive_context(DeviceKind::Handheld, keys, Some(412.));
    adaptive_sheet(
        ctx,
        SheetConfig::new("coexist-sheet", "新建收藏夹"),
        || {},
        view().test_id("coexist-body").flex_1().min_h_0().child(
            scroll().flex_1().child(
                view()
                    .p(px(16.))
                    .gap(px(12.))
                    .child(view().h(px(48.)).test_id("coexist-field"))
                    .child(view().h(px(44.)).test_id("coexist-save")),
            ),
        ),
    )
}

#[test]
fn adaptive_sheet_preserves_ime_bottom_padding_and_short_wide_right_drawer_safe_top()
-> Result<(), String> {
    let mut cfg = EngineConfig::new(windowed_root::<AdaptiveSheetFixture>());
    cfg.environment.os = Os::Android;
    cfg.viewport = Size {
        width: px(390.),
        height: px(700.),
    };
    cfg.environment.safe_area = Edges {
        top: px(24.),
        right: px(0.),
        bottom: px(16.),
        left: px(0.),
    };
    let mut ui = Headless::start(cfg).map_err(|e| e.to_string())?;
    ui.first_render()?;
    ui.wait_for("id:coexist-save")?;
    ui.set_environment("asymmetric insets", |env| {
        env.safe_area.left = px(32.);
        env.safe_area.right = px(8.);
    })?;
    let handle = ui
        .screen()
        .layout("id:sheet-handle")?
        .ok_or("sheet handle")?
        .bounds;
    assert!((handle.origin.x.0 + handle.size.width.0 / 2. - 195.).abs() < 1.);
    let before = ui
        .screen()
        .layout("id:coexist-save")?
        .ok_or("coexist-save before")?
        .bounds;

    ui.set_environment("open ime", |env| env.keyboard_height = px(300.))?;
    let lifted = ui
        .screen()
        .layout("id:coexist-save")?
        .ok_or("coexist-save lifted")?
        .bounds;
    assert!(lifted.origin.y.0 < before.origin.y.0);
    assert!(lifted.origin.y.0 + lifted.size.height.0 <= 700. - 300. + 1.);
    assert!(lifted.origin.y.0 >= 24.);

    ui.set_environment("close ime", |env| env.keyboard_height = px(0.))?;
    let restored = ui
        .screen()
        .layout("id:coexist-save")?
        .ok_or("coexist-save restored")?
        .bounds;
    assert!((restored.origin.y.0 - before.origin.y.0).abs() < 1.);

    ui.set_viewport(Size {
        width: px(915.),
        height: px(412.),
    })?;
    ui.set_environment("landscape safe area", |env| {
        env.safe_area = Edges {
            top: px(24.),
            right: px(16.),
            bottom: px(16.),
            left: px(48.),
        };
    })?;
    assert!(ui.screen().id("id:sheet-handle").is_err());
    let safe = Inset::new(24., 16., 16., 48.);
    let expected_ctx = UiContext::from_metrics(
        DeviceKind::Handheld,
        InputMode::Touch,
        Size {
            width: px(915.),
            height: px(412.),
        },
        safe,
        Some(412.),
    );
    assert_eq!(expected_ctx.window, WindowClass::ShortWide);
    let content_w = 915. - safe.left - safe.right;
    let player_w = (content_w * 0.54)
        .round()
        .clamp(260., (content_w - 240.).max(260.));
    let expected_drawer_w = (content_w - player_w).max(240.) + safe.right;
    let body = ui
        .screen()
        .layout("id:coexist-body")?
        .ok_or("coexist-body drawer")?
        .bounds;
    assert!((body.size.width.0 - (expected_drawer_w - safe.right)).abs() < 2.);
    assert!((body.origin.x.0 - (915. - expected_drawer_w)).abs() < 2.);
    let close = ui
        .screen()
        .layout("label:关闭")?
        .ok_or("close button in drawer")?
        .bounds;
    assert!(close.origin.y.0 >= safe.top + ui_nsh::tokens::space::XS);
    let field = ui
        .screen()
        .layout("id:coexist-field")?
        .ok_or("coexist-field drawer")?
        .bounds;
    assert!(field.origin.y.0 > close.origin.y.0);
    Ok(())
}
