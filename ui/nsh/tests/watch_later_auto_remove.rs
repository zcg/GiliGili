mod common;
use common::*;
use mobile_client::preferences::Preferences;
use nsh_core::Checked;
use std::time::Duration;

#[test]
fn tv_watch_later_auto_remove_settings_and_bar_toggle_work_and_stay_tv_only() -> Result<(), String>
{
    let private = tempfile::tempdir().map_err(|_| "tempdir")?;
    let root = private.path();

    {
        let mut ui = guest_in(root, true, false, false, true, None)?;
        ui.wait_for("id:rail-settings")?;
        ui.press("id:rail-settings")?;
        ui.wait_for("id:settings-autoplay")?;

        ui.press("id:settings-search")?;
        ui.wait_for("id:settings-query")?;
        ui.type_text("id:settings-query", "自动移出")?;
        ui.wait_for("id:find-settings-watch-later-auto-remove")?;
        ui.press("id:find-settings-watch-later-auto-remove")?;

        let setting = "id:settings-watch-later-auto-remove";
        ui.wait_for(setting)?;
        assert_eq!(
            ui.screen().accessibility_state(setting)?.checked,
            Some(Checked::False)
        );
        assert!(ui.screen().accessibility_state(setting)?.selected);

        key(&mut ui, "ok")?;
        ui.wait_until(
            "watch later auto remove enabled",
            Duration::from_secs(4),
            |s| {
                s.accessibility_state(setting)
                    .is_ok_and(|a| a.checked == Some(Checked::True))
            },
        )?;
        assert!(
            Preferences::load()
                .map_err(|_| "load enabled")?
                .watch_later_auto_remove
        );

        key(&mut ui, "ok")?;
        ui.wait_until(
            "watch later auto remove disabled",
            Duration::from_secs(4),
            |s| {
                s.accessibility_state(setting)
                    .is_ok_and(|a| a.checked == Some(Checked::False))
            },
        )?;
        assert!(
            !Preferences::load()
                .map_err(|_| "load disabled")?
                .watch_later_auto_remove
        );

        key(&mut ui, "back")?;
        ui.wait_for("id:side-rail")?;
    }

    {
        let mut tv_ui = guest_in(root, true, false, false, true, None)?;
        tv_ui.wait_for("id:rail-account")?;
        tv_ui.press("id:rail-account")?;
        tv_ui.wait_for("id:mine-history")?;
        tv_ui.press("id:mine-history")?;
        tv_ui.wait_for("id:library-section-1")?;
        tv_ui.press("id:library-section-1")?;

        let toggle = "id:watch-later-auto-remove";
        tv_ui.wait_for(toggle)?;
        assert!(!tv_ui.screen().accessibility_state(toggle)?.selected);

        key(&mut tv_ui, "up")?;
        for _ in 0..5 {
            key(&mut tv_ui, "right")?;
        }
        key(&mut tv_ui, "ok")?;
        tv_ui.wait_for("text:已开启播完自动移出")?;
        assert!(
            Preferences::load()
                .map_err(|_| "load tv bar enabled")?
                .watch_later_auto_remove
        );
        assert!(tv_ui.screen().accessibility_state(toggle)?.selected);

        key(&mut tv_ui, "ok")?;
        tv_ui.wait_for("text:已关闭播完自动移出")?;
        assert!(
            !Preferences::load()
                .map_err(|_| "load tv bar disabled")?
                .watch_later_auto_remove
        );
        assert!(!tv_ui.screen().accessibility_state(toggle)?.selected);
    }

    for (tv, secure, width) in [
        (false, true, Some(412)),
        (false, true, Some(800)),
        (true, false, None),
    ] {
        let mut ui = guest_in(root, tv, false, false, secure, width)?;
        if width == Some(412) {
            ui.wait_for("id:nav-mine")?;
            ui.press("id:nav-mine")?;
            ui.press("id:mine-settings")?;
        } else {
            ui.wait_for("id:rail-settings")?;
            ui.press("id:rail-settings")?;
        }
        ui.wait_for("id:settings")?;
        ui.press("id:settings-search")?;
        ui.wait_for("id:settings-query")?;
        ui.type_text("id:settings-query", "自动移出")?;
        ui.wait_for("text:没有匹配的设置")?;
        assert!(
            ui.screen()
                .id("id:find-settings-watch-later-auto-remove")
                .is_err()
        );
    }

    {
        let mut tablet_ui = guest_in(root, false, false, false, true, Some(800))?;
        tablet_ui.wait_for("id:rail-account")?;
        tablet_ui.press("id:rail-account")?;
        tablet_ui.wait_for("id:mine-history")?;
        tablet_ui.press("id:mine-history")?;
        tablet_ui.wait_for("id:library-section-1")?;
        tablet_ui.press("id:library-section-1")?;
        tablet_ui.wait_for("id:watch-later-0")?;
        assert!(tablet_ui.screen().id("id:watch-later-auto-remove").is_err());
    }
    Ok(())
}
